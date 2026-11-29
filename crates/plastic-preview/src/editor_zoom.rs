//! Application-interface zoom levels shared with the native View menu.
//!
//! Electron's `webContents.setZoomLevel` ladder is in half-level increments,
//! clamped to -3 through +3. GPUI expresses its app-wide text/layout base as a
//! rem size, so the scale factor is converted to a base rem size by the caller.

use anyhow::{Context, Result};
use gpui::{App, KeyBinding, MenuItem};
use serde_json::Value;
use std::path::{Path, PathBuf};

pub const MIN_LEVEL_TICKS: i8 = -6;
pub const MAX_LEVEL_TICKS: i8 = 6;
pub const DEFAULT_LEVEL_TICKS: i8 = 0;
pub const BASE_REM_PX: f32 = 16.0;
const LEVEL_STEP: f32 = 0.5;
const ZOOM_FACTOR_PER_LEVEL: f32 = 1.2;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct EditorZoom {
    ticks: i8,
}

#[derive(gpui::Action, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[action(namespace = view, no_json)]
pub(crate) enum ZoomAction {
    #[default]
    In,
    Out,
    ActualSize,
}

pub(crate) fn items(cx: &mut App) -> Vec<MenuItem> {
    use ZoomAction::*;
    #[cfg(target_os = "macos")]
    let shortcuts = ["cmd-=", "cmd--", "cmd-0"];
    #[cfg(not(target_os = "macos"))]
    let shortcuts = ["ctrl-=", "ctrl--", "ctrl-0"];
    cx.bind_keys([
        KeyBinding::new(shortcuts[0], In, None),
        KeyBinding::new(shortcuts[1], Out, None),
        KeyBinding::new(shortcuts[2], ActualSize, None),
    ]);
    vec![
        MenuItem::action("Zoom In", In),
        MenuItem::action("Zoom Out", Out),
        MenuItem::action("Actual Size", ActualSize),
    ]
}

pub(crate) fn apply_action(current: EditorZoom, action: ZoomAction) -> EditorZoom {
    match action {
        ZoomAction::In => current.zoom_in(),
        ZoomAction::Out => current.zoom_out(),
        ZoomAction::ActualSize => EditorZoom::actual_size(),
    }
}

pub(crate) fn load() -> EditorZoom {
    settings_path().ok().and_then(|path| read(&path).ok()).unwrap_or_default()
}

pub(crate) fn save(zoom: EditorZoom) -> Result<()> {
    let path = settings_path()?;
    write(&path, zoom)
}

fn settings_path() -> Result<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from)
        .filter(|path| path.is_absolute()).context("Set HOME to store editor zoom")?;
    Ok(settings_path_at(&home))
}

fn settings_path_at(home: &Path) -> PathBuf {
    home.join("Library/Application Support/plastic/editor-zoom.json")
}

fn read(path: &Path) -> Result<EditorZoom> {
    let bytes = std::fs::read(path).context("Read editor preferences")?;
    let value: Value = serde_json::from_slice(&bytes).context("Parse editor preferences")?;
    let ticks = value.get("zoom_level_ticks").and_then(Value::as_i64)
        .context("Read editor zoom preference")?;
    let ticks = i8::try_from(ticks).context("Invalid editor zoom preference")?;
    anyhow::ensure!((MIN_LEVEL_TICKS..=MAX_LEVEL_TICKS).contains(&ticks), "Invalid editor zoom preference");
    Ok(EditorZoom::from_ticks(ticks))
}

fn write(path: &Path, zoom: EditorZoom) -> Result<()> {
    crate::app::atomic_json(path, &serde_json::json!({ "zoom_level_ticks": zoom.ticks() }))
        .context("Save editor preferences")
}

impl EditorZoom {
    pub const fn from_ticks(ticks: i8) -> Self {
        Self {
            ticks: if ticks < MIN_LEVEL_TICKS {
                MIN_LEVEL_TICKS
            } else if ticks > MAX_LEVEL_TICKS {
                MAX_LEVEL_TICKS
            } else {
                ticks
            },
        }
    }

    pub const fn ticks(self) -> i8 {
        self.ticks
    }

    pub const fn level(self) -> f32 {
        self.ticks as f32 * LEVEL_STEP
    }

    /// Electron zoom level converted to its equivalent rendered scale.
    pub fn scale(self) -> f32 {
        ZOOM_FACTOR_PER_LEVEL.powf(self.level())
    }

    /// GPUI base em size that preserves fixed pixel dimensions at actual size.
    pub fn rem_size_px(self) -> f32 {
        BASE_REM_PX * self.scale()
    }

    pub(crate) fn from_rendered_rem_size(rem_size_px: f32) -> Self {
        (MIN_LEVEL_TICKS..=MAX_LEVEL_TICKS).map(Self::from_ticks)
            .find(|zoom| zoom.rem_size_px() == rem_size_px)
            .unwrap_or_default()
    }

    pub const fn zoom_in(self) -> Self {
        Self::from_ticks(self.ticks.saturating_add(1))
    }

    pub const fn zoom_out(self) -> Self {
        Self::from_ticks(self.ticks.saturating_sub(1))
    }

    pub const fn actual_size() -> Self {
        Self::from_ticks(DEFAULT_LEVEL_TICKS)
    }

    pub(crate) fn apply_action(self, action: ZoomAction) -> Self {
        apply_action(self, action)
    }

    pub(crate) fn store(self) -> Result<()> {
        save(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn electron_ladder_has_thirteen_half_level_steps() {
        let ladder: Vec<_> = (MIN_LEVEL_TICKS..=MAX_LEVEL_TICKS)
            .map(EditorZoom::from_ticks)
            .collect();
        assert_eq!(ladder.len(), 13);
        assert_eq!(ladder.first().unwrap().level(), -3.0);
        assert_eq!(ladder.last().unwrap().level(), 3.0);
        assert!(ladder.windows(2).all(|pair| pair[1].ticks() - pair[0].ticks() == 1));
        assert!((ladder.first().unwrap().scale() - 0.578_703_7).abs() < 1e-6);
        assert!((ladder.last().unwrap().scale() - 1.728).abs() < 1e-6);
    }

    #[test]
    fn rendered_rem_size_recovers_each_zoom_level() {
        for tick in MIN_LEVEL_TICKS..=MAX_LEVEL_TICKS {
            let zoom = EditorZoom::from_ticks(tick);
            assert_eq!(EditorZoom::from_rendered_rem_size(zoom.rem_size_px()), zoom);
        }
    }

    #[test]
    fn zoom_actions_clamp_and_actual_size_resets() {
        let low = EditorZoom::from_ticks(MIN_LEVEL_TICKS);
        let high = EditorZoom::from_ticks(MAX_LEVEL_TICKS);
        assert_eq!(low.zoom_out(), low);
        assert_eq!(high.zoom_in(), high);
        assert_eq!(EditorZoom::from_ticks(5).zoom_in().zoom_out().ticks(), 5);
        assert_eq!(EditorZoom::actual_size(), EditorZoom::default());
        assert_eq!(EditorZoom::actual_size().scale(), 1.0);
        assert_eq!(EditorZoom::default().rem_size_px(), BASE_REM_PX);
        assert_eq!(apply_action(high, ZoomAction::In), high);
        assert_eq!(apply_action(low, ZoomAction::Out), low);
        assert_eq!(apply_action(high, ZoomAction::ActualSize), EditorZoom::default());
    }

    #[test]
    fn preference_path_is_user_scoped_and_values_round_trip() {
        let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let home = std::env::temp_dir().join(format!("plastic-zoom-test-{}-{nonce}", std::process::id()));
        let path = settings_path_at(&home);
        assert!(path.starts_with(&home));
        write(&path, EditorZoom::from_ticks(5)).unwrap();
        assert_eq!(read(&path).unwrap(), EditorZoom::from_ticks(5));
        let _ = std::fs::remove_dir_all(&home);
    }
}

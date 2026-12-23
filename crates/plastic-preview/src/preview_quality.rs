//! Viewer quality for code graphics, the slow part of playback. Lower settings draw them smaller, and
//! draw the video inside them smaller too. Video, titles and captions keep the normal viewer size, and
//! exports never read this setting.
use super::{Context, Preview, div};
use crate::chrome::text_button;
use crate::theme as t;
use anyhow::Context as _;
use gpui::{AnyElement, MenuItem, prelude::*, px, rgb};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

pub(crate) const FULL: u32 = 100;
const ALL: [(u32, &str); 3] = [(FULL, "Full"), (75, "75%"), (50, "50%")];

/// One editor window per process, and its renderer thread reads this for each revision it receives.
static PERCENT: AtomicU32 = AtomicU32::new(FULL);

#[derive(gpui::Action, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[action(namespace = playback, no_json)]
pub(crate) struct SetQuality(pub u32);

pub(crate) fn percent() -> u32 {
    PERCENT.load(Ordering::Relaxed)
}

pub(crate) fn items() -> Vec<MenuItem> {
    ALL.into_iter().map(|(percent, label)| MenuItem::action(format!("Preview Quality: {label}"), SetQuality(percent))).collect()
}

/// Each quality keeps its own frames, so switching back is instant.
pub(crate) fn cache(base: &Path, percent: u32) -> PathBuf {
    if percent == FULL { base.to_owned() } else { base.join(format!("q{percent}")) }
}

fn settings_path() -> anyhow::Result<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from)
        .filter(|path| path.is_absolute()).context("Set HOME to store the preview quality")?;
    Ok(home.join("Library/Application Support/plastic/preview-quality.json"))
}

fn read(path: &Path) -> Option<u32> {
    let value: serde_json::Value = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    let saved = value["percent"].as_u64()?;
    ALL.into_iter().map(|(percent, _)| percent).find(|&percent| u64::from(percent) == saved)
}

pub(crate) fn load() {
    if let Some(percent) = settings_path().ok().and_then(|path| read(&path)) {
        PERCENT.store(percent, Ordering::Relaxed);
    }
}

impl Preview {
    pub(crate) fn set_preview_quality(&mut self, percent: u32) {
        self.quality_open = false;
        if percent == self::percent() { return; }
        PERCENT.store(percent, Ordering::Relaxed);
        let saved = settings_path().and_then(|path| crate::app::atomic_json(&path, &serde_json::json!({ "percent": percent })));
        if let Err(error) = saved {
            self.note = Some(format!("Could not save the preview quality: {error:#}"));
        }
        // Unchanged frames survive a new revision, so drop the pictures made at the old quality.
        if let Ok(mut ahead) = self.ahead.lock() {
            ahead.cache.clear();
        }
        self.error = self.error.take().filter(|(frame, _)| frame.is_none());
        self.send_project(Arc::new(self.project.clone()));
    }

    /// The quality button and its list, for the viewer's top bar.
    pub(crate) fn quality_menu(&self, cx: &Context<Self>) -> AnyElement {
        let current = percent();
        let label = ALL.iter().find(|(percent, _)| *percent == current).map_or("Full", |(_, label)| label);
        let button = t::keyboard_button(text_button("viewer-quality", format!("Quality: {label} ▾")))
            // An open tooltip would cover the list.
            .when(!self.quality_open, |button| button.tooltip(t::tip("Preview quality of code graphics")));
        let mut menu = div().flex().flex_col().items_end().gap(px(t::XS))
            .child(self.chrome.measured.editor_action(button, "viewer_quality", cx, |this, _, cx| {
                this.quality_open = !this.quality_open;
                cx.notify();
            }));
        if self.quality_open {
            let mut choices = div().flex().flex_col().p(px(t::XS)).gap(px(t::XS)).rounded(px(t::SM)).bg(rgb(t::SUNKEN));
            for (percent, name) in ALL {
                let choice = t::keyboard_button(text_button(("viewer-quality-option", percent), name))
                    .when(percent == current, |button| button.bg(rgb(t::ACCENT)));
                choices = choices.child(self.chrome.measured.editor_action(choice, format!("viewer_quality_{percent}"), cx,
                    move |this, window, cx| {
                        this.set_preview_quality(percent);
                        window.focus(&this.focus);
                        cx.notify();
                    }));
            }
            menu = menu.child(choices);
        }
        menu.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_listed_qualities_load_and_each_has_its_own_cache() {
        let path = std::env::temp_dir().join(format!("plastic-quality-{}.json", std::process::id()));
        for (saved, loaded) in [("{\"percent\":50}", Some(50)), ("{\"percent\":0}", None), ("{}", None), ("half", None)] {
            std::fs::write(&path, saved).unwrap();
            assert_eq!(read(&path), loaded, "{saved}");
        }
        std::fs::remove_file(&path).unwrap();
        assert_eq!(read(&path), None);
        let base = Path::new("/cache/preview");
        assert_eq!(cache(base, FULL), base, "full quality keeps the frames made before this setting existed");
        assert_ne!(cache(base, 50), cache(base, 75));
    }
}

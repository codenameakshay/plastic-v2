//! Viewer quality for code graphics, the slow part of playback. Lower settings draw them smaller, and
//! draw the video inside them smaller too. Video, titles and captions keep the normal viewer size, and
//! exports never read this setting.
use super::{Context, Lookahead, Preview, Project, div};
use crate::chrome::text_button;
use crate::theme as t;
use anyhow::Context as _;
use gpui::{AnyElement, MenuItem, prelude::*, px, rgb};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

pub(crate) const FULL: u32 = 100;
pub(crate) const ALL: [(u32, &str); 3] = [(FULL, "Full"), (75, "75%"), (50, "50%")];

/// One editor window per process, and its renderer thread reads this for each revision it receives.
static PERCENT: AtomicU32 = AtomicU32::new(FULL);
/// Serializes disk reads and writes so `load()` and `set()` cannot interleave stale values.
static IO: std::sync::Mutex<()> = std::sync::Mutex::new(());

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
    let _guard = IO.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(percent) = settings_path().ok().and_then(|path| read(&path)) {
        PERCENT.store(percent, Ordering::Relaxed);
    }
}

fn set_at(path: &Path, percent: u32) -> anyhow::Result<bool> {
    anyhow::ensure!(ALL.iter().any(|(p, _)| *p == percent), "Choose Full, 75% or 50% preview quality.");
    let _guard = IO.lock().unwrap_or_else(|e| e.into_inner());
    if percent == self::percent() { return Ok(false); }
    crate::app::atomic_json(path, &serde_json::json!({ "percent": percent }))?;
    PERCENT.store(percent, Ordering::Relaxed);
    Ok(true)
}

pub(crate) fn set(percent: u32) -> anyhow::Result<bool> {
    let path = settings_path()?;
    set_at(&path, percent)
}

/// Drops the pictures made at the old quality; unchanged ones would survive a new revision. The version
/// moves too, so the renderer cannot add one more old picture before that revision reaches it.
fn forget_pictures(ahead: &mut Lookahead) {
    ahead.invalidate();
}

/// The project in the viewer: an open crop or drag shows its draft.
fn shown_project(draft: Option<&Arc<Project>>, project: &Project) -> Arc<Project> {
    draft.cloned().unwrap_or_else(|| Arc::new(project.clone()))
}

impl Preview {
    pub(crate) fn set_preview_quality(&mut self, percent: u32) {
        self.quality_open = false;
        if percent == self::percent() { return; }
        if let Err(error) = set(percent) {
            self.note = Some(format!("Could not save the preview quality: {error:#}"));
        }
        if let Ok(mut ahead) = self.ahead.lock() {
            forget_pictures(&mut ahead);
        }
        self.error = self.error.take().filter(|(frame, _)| frame.is_none());
        self.send_project(shown_project(self.draft.as_ref(), &self.project));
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

    fn project(name: &str) -> Project {
        Project {
            id: "p".into(), name: name.into(),
            canvas: plastic_core::model::Canvas { width: 16, height: 16, fps: 30, sample_rate: 48_000 },
            media: Default::default(), tracks: vec![], markers: vec![], provenance: None,
        }
    }

    #[test]
    fn a_picture_finished_during_the_switch_is_not_kept() {
        let project = Arc::new(project("p"));
        let request = crate::RenderRequest { frame: 0, generation: 0 };
        let mut ahead = Lookahead { picture_project: Some(project.clone()), ..Default::default() };
        let renderer_version = ahead.version;
        ahead.cache.insert(0, vec![1]);
        forget_pictures(&mut ahead);
        // The renderer has not received the new revision yet and finishes an old picture.
        if ahead.publish_exact(request, renderer_version, std::time::Instant::now()) {
            ahead.cache.insert(0, vec![1]);
        }
        ahead.set_picture_project(project);
        assert!(ahead.cache.is_empty(), "an old-quality picture survived the switch");
    }

    #[test]
    fn a_quality_change_keeps_an_open_draft_on_screen() {
        let (saved, draft) = (project("saved"), Arc::new(project("draft")));
        assert_eq!(shown_project(Some(&draft), &saved).name, "draft");
        assert_eq!(shown_project(None, &saved).name, "saved");
    }

    #[test]
    fn failed_save_does_not_mutate_in_memory_quality() {
        let scratch = crate::PreviewCache::new(true).unwrap();
        let before = percent();
        // Writing through a file-as-directory path must fail and leave PERCENT unchanged.
        let blocker = scratch.path.join("not-a-dir");
        std::fs::write(&blocker, b"x").unwrap();
        let target = if before == 50 { 75 } else { 50 };
        assert!(set_at(&blocker.join("preview-quality.json"), target).is_err());
        assert_eq!(percent(), before);
        // Valid write updates PERCENT cleanly; restore afterward.
        let good = scratch.path.join("preview-quality.json");
        assert_eq!(set_at(&good, target).unwrap(), true);
        assert_eq!(percent(), target);
        let _ = set_at(&good, before);
    }
}

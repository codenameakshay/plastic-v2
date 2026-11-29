//! Native Edit menu actions and clipboard routing for Plastic text fields.

use gpui::{App, MenuItem};

#[derive(gpui::Action, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[action(namespace = menu, no_json)]
pub(crate) enum TextMenu {
    #[default]
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    SelectAll,
}

impl TextMenu {
    pub(crate) const fn shortcut(self) -> &'static str {
        match self {
            Self::Undo => "cmd-z",
            Self::Redo => "cmd-shift-z",
            Self::Cut => "cmd-x",
            Self::Copy => "cmd-c",
            Self::Paste => "cmd-v",
            Self::SelectAll => "cmd-a",
        }
    }

    pub(crate) fn items() -> Vec<MenuItem> {
        use TextMenu::*;
        vec![
            MenuItem::action("Undo", Undo),
            MenuItem::action("Redo", Redo),
            MenuItem::separator(),
            MenuItem::action("Cut", Cut),
            MenuItem::action("Copy", Copy),
            MenuItem::action("Paste", Paste),
            MenuItem::action("Select All", SelectAll),
        ]
    }
}

struct ProofClipboard(String);
impl gpui::Global for ProofClipboard {}

fn use_proof_clipboard() -> bool {
    crate::app::proof_build()
        && std::env::var("PLASTIC_GUI_INVISIBLE").as_deref() == Ok("1")
}

/// Read from the isolated proof clipboard in invisible background proofs, or the
/// native clipboard during normal interactive use.
pub(crate) fn paste(cx: &App) -> Option<String> {
    if use_proof_clipboard() {
        cx.try_global::<ProofClipboard>().map(|clipboard| clipboard.0.clone())
    } else {
        cx.read_from_clipboard().and_then(|item| item.text())
    }
}

/// Write to the isolated proof clipboard in invisible background proofs, or the
/// native clipboard during normal interactive use.
pub(crate) fn copy(cx: &mut App, text: String) {
    if use_proof_clipboard() {
        cx.set_global(ProofClipboard(text));
    } else {
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
    }
}

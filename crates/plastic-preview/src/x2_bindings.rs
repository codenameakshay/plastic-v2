use anyhow::{Context as _, Result, ensure};
use gpui::{App, KeyBinding, Keymap, Keystroke};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::pro_tools::Tool as Pick;
use crate::pro_workspace::Workspace as Space;
use crate::w2_timeline_wiring::Shortcut;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Command {
    Play, FasterPlayback, SlowerPlayback, SeekBack, SeekForward, FrameBack, FrameForward, Beginning, End,
    Split, SplitMode, TrimStart, TrimEnd, RippleDelete, ZoomIn, ZoomOut, Marker, Keyframe,
    SelectAll, Undo, Redo, Title, Captions, Colour, ToggleLibrary, Save, KeepLocal, Export,
    Copy, Cut, Paste, PasteEffects, Duplicate, TakeExternal, MarkerBack, MarkerForward,
    NudgeBack, NudgeForward,
    JogReverse, JogStop, JogForward, MarkIn, MarkOut, ClearRange, PlayRange, ToggleLoop,
    PrevEdit, NextEdit, GoToTimecode, Guides, Scopes, Append, InsertEdit, Overwrite,
    Tool(Pick),
    Workspace(Space),
    Timeline(Shortcut),
}

pub(crate) struct ShortcutSpec {
    pub command: Command,
    pub id: &'static str,
    pub name: &'static str,
    keys: &'static [&'static str],
}

use Command::*;

impl Command {
    pub(crate) fn group(self) -> &'static str {
        match self {
            Play | FasterPlayback | SlowerPlayback | SeekBack | SeekForward
            | FrameBack | FrameForward | Beginning | End | MarkerBack | MarkerForward
            | JogReverse | JogStop | JogForward | PrevEdit | NextEdit | GoToTimecode
            | MarkIn | MarkOut | ClearRange | PlayRange | ToggleLoop => "Playback",
            Split | SplitMode | TrimStart | TrimEnd | Timeline(_) | RippleDelete
            | ZoomIn | ZoomOut | Marker | Keyframe | SelectAll | Undo | Redo
            | Copy | Cut | Paste | PasteEffects | Duplicate | NudgeBack | NudgeForward
            | Tool(_) | Append | InsertEdit | Overwrite => "Timeline",
            Title | Captions | Colour => "Tools",
            ToggleLibrary | Workspace(_) | Guides | Scopes | Save | KeepLocal
            | TakeExternal | Export => "Project and panels",
        }
    }
}

macro_rules! shortcuts {
    ($(($command:expr, $id:literal, $name:literal $(, $key:literal)*)),+ $(,)?) => {
        pub(crate) const SHORTCUTS: &[ShortcutSpec] = &[
            $(ShortcutSpec { command: $command, id: $id, name: $name, keys: &[$($key),*] }),+
        ];
    };
}

shortcuts![
    (Play, "play", "Play / pause", "space"),
    (FasterPlayback, "playback-faster", "Faster playback", "shift-."),
    (SlowerPlayback, "playback-slower", "Slower playback", "shift-,"),
    (SeekBack, "seek-back", "Seek back five seconds", "left"),
    (SeekForward, "seek-forward", "Seek forward five seconds", "right"),
    (FrameBack, "frame-back", "Previous frame", ","),
    (FrameForward, "frame-forward", "Next frame", "."),
    (Beginning, "beginning", "First frame", "home"),
    (End, "end", "Last frame", "end"),
    (Split, "split", "Split at playhead", "s"),
    (SplitMode, "split-mode", "Blade tool", "b"),
    (TrimStart, "trim-start", "Trim start to playhead"),
    (TrimEnd, "trim-end", "Trim end to playhead"),
    (Timeline(Shortcut::Delete), "delete", "Delete selection or gap", "backspace", "delete"),
    (RippleDelete, "ripple-delete", "Ripple delete selection", "shift-backspace", "shift-delete"),
    (ZoomIn, "zoom-in", "Zoom in", "=", "+"),
    (ZoomOut, "zoom-out", "Zoom out", "-"),
    (Timeline(Shortcut::Transition), "transition", "Add transition at playhead", "t"),
    (Timeline(Shortcut::Mute), "mute", "Mute selected", "m"),
    (Timeline(Shortcut::RemoveSilences), "remove-silences", "Remove silences", "shift-s"),
    (Marker, "marker", "Add marker", "shift-m"),
    (Keyframe, "keyframe", "Add keyframe", "alt-k"),
    (Timeline(Shortcut::KeyframeLanes), "keyframe-lanes", "Toggle keyframe lanes", "u"),
    (SelectAll, "select-all", "Select all", "cmd-a"),
    (Undo, "undo", "Undo", "cmd-z"),
    (Redo, "redo", "Redo", "cmd-shift-z"),
    (Title, "title", "Add title", "shift-t"),
    (Captions, "captions", "Captions", "c"),
    (Colour, "colour", "Colour", "g"),
    (ToggleLibrary, "toggle-library", "Toggle Library", "["),
    (Save, "save", "Save", "cmd-s"),
    (KeepLocal, "keep-local", "Save local changes over conflicts", "cmd-shift-s"),
    (Export, "export", "Export", "cmd-e"),
    (Copy, "copy", "Copy selection", "cmd-c"),
    (Cut, "cut", "Cut selection", "cmd-x"),
    (Paste, "paste", "Paste", "cmd-v"),
    (PasteEffects, "paste-effects", "Paste effects", "alt-cmd-v"),
    (Duplicate, "duplicate", "Duplicate selection", "cmd-d"),
    (TakeExternal, "take-external", "Use saved project", "cmd-r"),
    (MarkerBack, "marker-back", "Previous marker", "alt-left"),
    (MarkerForward, "marker-forward", "Next marker", "alt-right"),
    (NudgeBack, "nudge-back", "Nudge selection left", "shift-left", "cmd-left"),
    (NudgeForward, "nudge-forward", "Nudge selection right", "shift-right", "cmd-right"),
    (JogReverse, "jog-reverse", "Jog reverse", "j"),
    (JogStop, "jog-stop", "Stop jogging", "k"),
    (JogForward, "jog-forward", "Jog forward", "l"),
    (MarkIn, "mark-in", "Mark In", "i"),
    (MarkOut, "mark-out", "Mark Out", "o"),
    (ClearRange, "clear-range", "Clear In and Out", "alt-x"),
    (PlayRange, "play-range", "Play In to Out", "/"),
    (ToggleLoop, "toggle-loop", "Toggle loop", "cmd-l"),
    (PrevEdit, "prev-edit", "Previous edit", "up"),
    (NextEdit, "next-edit", "Next edit", "down"),
    (GoToTimecode, "go-to-timecode", "Go to timecode", "ctrl-p"),
    (Tool(Pick::Select), "tool-select", "Select tool", "a"),
    (Tool(Pick::Ripple), "tool-ripple", "Ripple tool", "r"),
    (Tool(Pick::Roll), "tool-roll", "Roll tool", "n"),
    (Tool(Pick::Slip), "tool-slip", "Slip tool", "y"),
    (Tool(Pick::Hand), "tool-hand", "Hand tool", "h"),
    (Tool(Pick::Zoom), "tool-zoom", "Zoom tool", "z"),
    (Workspace(Space::Edit), "workspace-edit", "Edit workspace", "alt-1"),
    (Workspace(Space::Colour), "workspace-colour", "Colour workspace", "alt-2"),
    (Workspace(Space::Audio), "workspace-audio", "Audio workspace", "alt-3"),
    (Workspace(Space::Deliver), "workspace-deliver", "Deliver workspace", "alt-4"),
    (Guides, "guides", "Viewer guides", "'"),
    (Scopes, "scopes", "Scopes", "alt-s"),
    (Append, "append", "Append source to timeline", "e"),
    (InsertEdit, "insert-edit", "Insert source at playhead", "w"),
    (Overwrite, "overwrite", "Overwrite with source", "d"),
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Preset {
    #[default]
    Plastic,
    Premiere,
    Resolve,
    FinalCut,
    CapCut,
}

impl Preset {
    pub(crate) const ALL: [Self; 5] = [Self::Plastic, Self::Premiere, Self::Resolve, Self::FinalCut, Self::CapCut];

    fn id(self) -> &'static str {
        match self {
            Self::Plastic => "plastic",
            Self::Premiere => "premiere",
            Self::Resolve => "resolve",
            Self::FinalCut => "final-cut",
            Self::CapCut => "capcut",
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Plastic => "Plastic",
            Self::Premiere => "Premiere Pro",
            Self::Resolve => "DaVinci Resolve",
            Self::FinalCut => "Final Cut Pro",
            Self::CapCut => "CapCut",
        }
    }

    fn keys(self, spec: &ShortcutSpec) -> &'static [&'static str] {
        match (self, spec.command) {
            (Self::Premiere, Split) => &["cmd-k"],
            (Self::Premiere, Timeline(Shortcut::KeyframeLanes)) => &["+"],
            (Self::Premiere, ZoomIn) => &["="],
            (Self::Premiere, Tool(Pick::Select)) => &["v"],
            (Self::Resolve, Split) => &["cmd-\\"],
            (Self::FinalCut | Self::CapCut, Split) => &["cmd-b"],
            (Self::CapCut, Timeline(Shortcut::Mute)) => &["shift-m"],
            (Self::CapCut, Marker) => &["alt-m"],
            _ => spec.keys,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Bindings {
    pub preset: Preset,
    overrides: BTreeMap<&'static str, Option<String>>,
    active: Vec<(Command, Keystroke)>,
}

impl gpui::Global for Bindings {}

impl Default for Bindings {
    fn default() -> Self { Self::for_preset(Preset::Plastic) }
}

impl Bindings {
    pub(crate) fn for_preset(preset: Preset) -> Self {
        let mut bindings = Self { preset, overrides: BTreeMap::new(), active: Vec::new() };
        bindings.resolve().expect("built-in shortcut presets must be valid");
        bindings
    }

    pub(crate) fn customized(&self, id: &str) -> bool { self.overrides.contains_key(id) }

    pub(crate) fn reset(&self, spec: &ShortcutSpec) -> Result<Self> {
        self.with_override(spec, None)
    }

    pub(crate) fn unbind(&self, spec: &ShortcutSpec) -> Result<Self> {
        let custom = (!self.preset.keys(spec).is_empty()).then_some(None);
        self.with_override(spec, custom)
    }

    pub(crate) fn rebind(&self, spec: &ShortcutSpec, key: &Keystroke) -> Result<Self> {
        let key = parse(&key.unparse())?;
        let custom = (!self.preset.keys(spec).iter().any(|default| {
            Keystroke::parse(default).is_ok_and(|default| default == key)
        })).then(|| Some(key.unparse()));
        self.with_override(spec, custom)
    }

    fn with_override(&self, spec: &ShortcutSpec, key: Option<Option<String>>) -> Result<Self> {
        let mut next = self.clone();
        if let Some(key) = key { next.overrides.insert(spec.id, key); }
        else { next.overrides.remove(spec.id); }
        next.resolve()?;
        Ok(next)
    }

    fn resolve(&mut self) -> Result<()> {
        let mut seen = Vec::<(&str, Keystroke)>::new();
        let mut active = Vec::new();
        for spec in SHORTCUTS {
            let custom = self.overrides.get(spec.id).map(|key| key.as_deref());
            let keys: &[&str] = match &custom {
                Some(key) => key.as_slice(),
                None => self.preset.keys(spec),
            };
            for key in keys {
                let key = parse(key)?;
                if let Some((name, _)) = seen.iter().find(|(_, existing)| *existing == key) {
                    anyhow::bail!("{} is already used by {name}.", label(&key));
                }
                seen.push((spec.name, key.clone()));
                active.push((spec.command, key));
            }
        }
        self.active = active;
        Ok(())
    }

    pub(crate) fn label(&self, command: Command) -> String {
        let keys: Vec<_> = self.active.iter().filter(|(active, _)| *active == command)
            .map(|(_, key)| label(key)).collect();
        if keys.is_empty() { "Unassigned".into() } else { keys.join(" / ") }
    }

    pub(crate) fn is_bound(&self, command: Command) -> bool {
        self.active.iter().any(|(active, _)| *active == command)
    }

    pub(crate) fn tip(&self, text: &str, command: Command) -> String {
        if self.is_bound(command) {
            format!("{text} ({})", self.label(command))
        } else {
            text.to_owned()
        }
    }

    pub(crate) fn command_palette_uses_cmd_k(&self) -> bool {
        Keystroke::parse("cmd-k").is_ok_and(|key| self.command(&key).is_none())
    }

    pub(crate) fn command(&self, key: &Keystroke) -> Option<Command> {
        let (key, mods) = shortcut_parts(key);
        self.active.iter().find(|(_, stroke)| key == stroke.key && mods == stroke.modifiers)
            .map(|(command, _)| *command)
    }

    pub(crate) fn timeline_keys(&self) -> impl Iterator<Item = KeyBinding> + '_ {
        self.active.iter().filter_map(|(command, key)| {
            let Timeline(action) = command else { return None };
            Some(KeyBinding::new(&key.unparse(), *action, None))
        })
    }

    fn replace_timeline_keys(&self, keymap: &Keymap) -> Vec<KeyBinding> {
        keymap.bindings()
            .filter(|binding| !binding.action().as_any().is::<Shortcut>())
            .cloned()
            .chain(self.timeline_keys())
            .collect()
    }

    pub(crate) fn install(self, cx: &mut App) {
        let keys = self.replace_timeline_keys(&cx.key_bindings().borrow());
        cx.clear_key_bindings();
        cx.bind_keys(keys);
        cx.set_global(self);
    }

    pub(crate) fn load(file: &Path) -> Result<Self> {
        let bytes = match std::fs::read(file) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(error.into()),
        };
        let saved: Value = serde_json::from_slice(&bytes).context("Read keyboard shortcuts")?;
        let preset = Preset::ALL.into_iter().find(|preset| saved["preset"].as_str() == Some(preset.id()))
            .context("Unknown shortcut preset")?;
        let mut bindings = Self::for_preset(preset);
        for (id, value) in saved["overrides"].as_object().context("Read shortcut overrides")? {
            let Some(spec) = SHORTCUTS.iter().find(|spec| spec.id == id) else { continue };
            let key = if value.is_null() { None } else {
                Some(parse(value.as_str().context("Read custom shortcut")?)?.unparse())
            };
            bindings.overrides.insert(spec.id, key);
        }
        bindings.resolve()?;
        Ok(bindings)
    }

    pub(crate) fn save(&self, file: &Path) -> Result<()> {
        crate::app::atomic_json(file, &json!({"preset": self.preset.id(), "overrides": self.overrides}))
            .context("Save keyboard shortcuts")
    }
}

pub(crate) fn tip_for(text: &str, command: Command, cx: &App) -> String {
    cx.global::<Bindings>().tip(text, command)
}

pub(crate) fn settings_file() -> Result<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from).filter(|path| path.is_absolute())
        .map(|path| path.join("Library/Application Support/plastic/keyboard-shortcuts.json"))
        .context("Set HOME to save keyboard shortcuts")
}

fn parse(value: &str) -> Result<Keystroke> {
    let mut key = Keystroke::parse(value)?;
    let (name, mods) = shortcut_parts(&key);
    if name != key.key {
        key.key = name.into();
        key.modifiers = mods;
    }
    ensure!(key.key_char.is_none() && valid_key(&key.key), "Choose a letter, number, or editing key.");
    ensure!(!reserved(&key), "{} is reserved by Plastic or macOS.", label(&key));
    Ok(key)
}

fn shortcut_parts(key: &Keystroke) -> (&str, gpui::Modifiers) {
    let mut mods = key.modifiers;
    let name = match key.key.as_str() {
        ">" => ".",
        "<" => ",",
        other => return (other, mods),
    };
    mods.shift = true;
    (name, mods)
}

fn valid_key(key: &str) -> bool {
    key.len() == 1 && key.as_bytes()[0].is_ascii_graphic()
        || matches!(key, "space" | "backspace" | "delete" | "left" | "right" | "up" | "down"
            | "home" | "end" | "pageup" | "pagedown" | "insert" | "tab" | "escape" | "enter")
        || key.strip_prefix('f').and_then(|number| number.parse::<u8>().ok()).is_some_and(|n| (1..=20).contains(&n))
}

fn reserved(key: &Keystroke) -> bool {
    let m = &key.modifiers;
    matches!(key.key.as_str(), "escape" | "tab" | "enter" | "return" | "?")
        || (m.platform && matches!(key.key.as_str(), "q" | "w"))
        || ["shift-/", "cmd-n", "cmd-o", "cmd-i", "cmd-shift-o", "cmd-t", "cmd-,", "cmd-/",
            "cmd-shift-]", "cmd-shift-[", "cmd-shift-j", "cmd-shift-e", "cmd-shift-b",
            "cmd-h", "cmd-alt-h", "cmd-m", "cmd-ctrl-f", "cmd-space", "cmd-alt-escape",
            "cmd-1", "cmd-2", "cmd-3", "cmd-4", "cmd-5", "cmd-6", "cmd-7", "cmd-8", "cmd-9"]
            .into_iter().any(|reserved| Keystroke::parse(reserved).is_ok_and(|stroke| stroke == *key))
}

fn label(key: &Keystroke) -> String {
    let m = &key.modifiers;
    let mut text = String::new();
    for (on, mark) in [(m.function, "Fn "), (m.control, "⌃"), (m.alt, "⌥"), (m.shift, "⇧"), (m.platform, "⌘")] {
        if on { text.push_str(mark); }
    }
    match key.key.as_str() {
        "left" => text.push('←'), "right" => text.push('→'),
        "up" => text.push('↑'), "down" => text.push('↓'),
        "backspace" => text.push('⌫'), "delete" => text.push('⌦'),
        "space" => text.push_str("Space"),
        "home" => text.push_str("Home"), "end" => text.push_str("End"),
        key => text.push_str(&key.to_ascii_uppercase()),
    }
    text
}

#[cfg(test)]
#[path = "x2_bindings_tests.rs"]
mod x2_bindings_tests;

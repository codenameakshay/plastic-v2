//! Selection transactions and track controls. All mutations use the same undo path.
use super::*;
use crate::theme as t;
use crate::u6d_picker::{Color, Format, SWATCHES};
use plastic_core::model::{Marker, TrackKind};
use plastic_core::time::Time;

#[cfg(test)]
#[path = "u1_inspector_fonts.rs"]
mod u1_inspector_fonts;

pub fn track_locked(project: &Project, item: &str) -> bool {
    ops::find(project, item).is_some_and(|(track, _)| project.tracks[track].locked)
}

pub(crate) fn blocked_lane<'a>(project: &'a Project, op: &Op) -> Option<&'a str> {
    let item_track = |item: &str| ops::find(project, item).map(|(t, _)| &project.tracks[t]);
    let locked = |track: &str| project.tracks.iter().find(|t| t.id == track && t.locked)
        .map(|t| t.id.as_str());
    match op {
        Op::Move { item, to_track, .. } => item_track(item).filter(|t| t.locked)
            .map(|t| t.id.as_str()).or_else(|| locked(to_track.as_deref()?)),
        Op::TrimStart { item, .. } | Op::TrimEnd { item, .. } | Op::Split { item, .. }
        | Op::Delete { item } | Op::Patch { item, .. } => item_track(item).filter(|t| t.locked).map(|t| t.id.as_str()),
        Op::Insert { track, .. } => locked(track),
        Op::Batch { ops } => ops.iter().find_map(|op| blocked_lane(project, op)),
        Op::RippleDelete { ranges } => project.tracks.iter().find(|t| t.locked && ranges.iter()
            .any(|(start, _)| t.items.iter().any(|i| i.end > *start))).map(|t| t.id.as_str()),
        _ => None,
    }
}

pub fn move_selection(project: &Project, ids: &[String], delta: Time) -> Option<Op> {
    let items: Vec<_> = ids
        .iter()
        .filter_map(|id| {
            ops::find(project, id)
                .filter(|(t, _)| !project.tracks[*t].locked)
                .map(|(t, i)| &project.tracks[t].items[i])
        })
        .collect();
    let earliest = items.iter().map(|i| i.start).min()?;
    let delta = delta.max(Time::ZERO - earliest);
    if delta == Time::ZERO {
        return None;
    }
    let moves: Option<Vec<_>> = items
        .iter()
        .map(|item| {
            Some(Op::Move {
                item: item.id.clone(),
                start: Time(item.start.0.checked_add(delta.0)?),
                to_track: None,
            })
        })
        .collect();
    Some(Op::Batch { ops: moves? })
}

/// In-window text entry. The editor window keeps key focus, so typed text always lands here;
/// a separate dialog process (osascript) cannot take focus from an active app on current macOS.
// ponytail: key events only (no IME composition or cursor movement); add an EntityInputHandler if needed.
type PromptGuard = Box<dyn Fn(&Project, &str) -> bool>;

pub struct Prompt {
    pub label: &'static str,
    pub field: TextField,
    item: String,
    edit: PromptEdit,
}

enum PromptEdit {
    Dialog { validate: Option<PromptGuard>, make: Box<dyn Fn(String) -> DialogEdit> },
    Color(Box<ColorPrompt>),
    Font(FontSearch),
    Lut,
}

struct ColorPrompt {
    original: plastic_core::model::Item,
    path: &'static [&'static str],
    format: Format,
    alpha: u8,
    hue: f32,
    sample: Option<Receiver<Option<Color>>>,
}

impl ColorPrompt {
    fn fill(&mut self, color: Color, text: &mut String) {
        self.alpha = color.0[3];
        *text = color.format(self.format);
    }

    fn displayed(&self, text: &str) -> Color {
        self.format.parse(text, self.alpha).unwrap_or(Color([255, 255, 255, self.alpha]))
    }
}

struct FontSearch {
    families: Vec<String>,
    selected: usize,
    targets: Vec<String>,
}

impl FontSearch {
    fn targets_current(&self, project: &Project, selected: &[String]) -> bool {
        !selected.is_empty() && selected == self.targets && selected.iter().all(|id| {
            ops::find(project, id).is_some_and(|(track, item)| {
                matches!(project.tracks[track].items[item].content, plastic_core::model::Content::Text { .. })
            })
        })
    }

    fn matches(&self, query: &str) -> Vec<&str> {
        let query = query.trim().to_lowercase();
        let mut matches: Vec<_> = self.families.iter().filter_map(|family| {
            let name = family.to_lowercase();
            let at = name.find(&query)?;
            Some((name != query, at, family.as_str()))
        }).collect();
        matches.sort_unstable();
        matches.into_iter().map(|(_, _, name)| name).collect()
    }

    fn choice(&self, query: &str, selected: usize) -> Option<(&'static [&'static str], serde_json::Value)> {
        let family = self.matches(query).get(selected).copied()?;
        let path: &[&str] = &["style", "font_family"];
        Some((path, nested(path, serde_json::json!(family))))
    }
}

/// A key in the unsaved-changes prompt: Some(true) closes the window, Some(false) keeps
/// editing, None keeps asking. Return closes only when the guarded `save` left nothing unsaved.
pub fn close_step(key: &str, save: impl FnOnce() -> bool) -> Option<bool> {
    match key {
        "enter" | "return" => Some(save()),
        "d" => Some(true),
        "escape" => Some(false),
        _ => None,
    }
}

fn close_save_button() -> gpui::Stateful<gpui::Div> {
    crate::chrome::flex_row().id("close_save").flex_none().px(px(t::MD))
        .rounded(px(t::SM)).cursor_pointer().text_size(t::ui(t::UI))
        .bg(rgb(t::PRIMARY_BUTTON)).text_color(rgb(t::PAGE))
        .hover(|s| s.bg(rgb(t::SECONDARY))).active(|s| s.bg(rgb(t::RING)))
        .child("Save")
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ClosePrompt {
    Editing,
    Asking,
    Saving,
    Saved,
}

impl ClosePrompt {
    pub fn visible(self) -> bool {
        self != Self::Editing
    }

    pub fn saved(&mut self) {
        if *self == Self::Saving {
            *self = Self::Saved;
        }
    }

    pub fn settle(&mut self, checking: bool) -> bool {
        if checking && *self == Self::Saving {
            return false;
        }
        if matches!(*self, Self::Saved | Self::Saving) {
            return std::mem::replace(self, Self::Editing) == Self::Saved;
        }
        false
    }
}

fn prompt_target_current(prompt: &Prompt, project: &Project) -> bool {
    match &prompt.edit {
        PromptEdit::Dialog { validate: Some(validate), .. } => validate(project, &prompt.item),
        PromptEdit::Color(color) => ops::find(project, &prompt.item).is_some_and(|(t, i)| {
            !project.tracks[t].locked && project.tracks[t].items[i] == color.original
        }),
        _ => true,
    }
}

#[derive(Debug, PartialEq)]
pub enum PromptKey {
    Submit,
    Cancel,
    Edited,
    Copy(String),
    Ignored,
}

/// Applies one keystroke with the shared text-field cursor, selection and history
/// model. Modal prompts keep their existing first-line-only paste behavior.
pub fn prompt_input(
    field: &mut TextField,
    key: &gpui::Keystroke,
    paste: impl FnOnce() -> Option<String>,
) -> PromptKey {
    let result = field.key(key, || paste().map(|value| {
        value.lines().next().unwrap_or_default().to_owned()
    }));
    match result {
        FieldKey::Commit => PromptKey::Submit,
        FieldKey::Cancel => PromptKey::Cancel,
        FieldKey::Copy(text) => PromptKey::Copy(text),
        FieldKey::Edited | FieldKey::Moved => PromptKey::Edited,
        FieldKey::Ignored => PromptKey::Ignored,
    }
}

/// The inline text editor's buffer: byte offsets of the caret and the other end of the selection.
#[derive(Debug, Clone, PartialEq)]
pub struct TextField {
    pub text: String,
    pub cursor: usize,
    pub anchor: usize,
    /// Shift+Return inserts a newline (text titles); captions are one line.
    pub multiline: bool,
    undo: Vec<(String, usize, usize)>,
    redo: Vec<(String, usize, usize)>,
}

#[derive(Debug, PartialEq)]
pub enum FieldKey {
    Commit,
    Cancel,
    Edited,
    Moved,
    /// ⌘C / ⌘X: put this on the clipboard.
    Copy(String),
    Ignored,
}

fn prev_char(s: &str, i: usize) -> usize {
    s[..i].char_indices().next_back().map_or(0, |(n, _)| n)
}

fn next_char(s: &str, i: usize) -> usize {
    s[i..].chars().next().map_or(i, |c| i + c.len_utf8())
}

/// ⌥← : skip non-word characters, then the word before the caret.
fn prev_word(s: &str, mut i: usize) -> usize {
    let word = |i: usize| {
        s[..i]
            .chars()
            .next_back()
            .is_some_and(char::is_alphanumeric)
    };
    while i > 0 && !word(i) {
        i = prev_char(s, i);
    }
    while i > 0 && word(i) {
        i = prev_char(s, i);
    }
    i
}

/// ⌥→ : skip non-word characters, then the word after the caret.
fn next_word(s: &str, mut i: usize) -> usize {
    let word = |i: usize| s[i..].chars().next().is_some_and(char::is_alphanumeric);
    while i < s.len() && !word(i) {
        i = next_char(s, i);
    }
    while i < s.len() && word(i) {
        i = next_char(s, i);
    }
    i
}

impl TextField {
    pub fn new(text: &str, multiline: bool) -> TextField {
        TextField {
            text: text.into(),
            cursor: text.len(),
            anchor: 0,
            multiline,
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }

    pub fn selection(&self) -> std::ops::Range<usize> {
        self.cursor.min(self.anchor)..self.cursor.max(self.anchor)
    }

    fn select_all(&mut self) {
        self.anchor = 0;
        self.cursor = self.text.len();
    }

    fn replace_all(&mut self, text: &str) {
        self.text.clear();
        self.text.push_str(text);
        self.undo.clear();
        self.redo.clear();
        self.select_all();
    }

    pub(crate) fn code_key(&mut self, key: &gpui::Keystroke, paste: impl FnOnce() -> Option<String>) -> FieldKey {
        if matches!(key.key.as_str(), "enter" | "return") {
            if key.modifiers.platform || key.modifiers.control { return FieldKey::Commit; }
            self.replace("\n");
            return FieldKey::Edited;
        }
        if matches!(key.key.as_str(), "up" | "down") && !key.modifiers.platform && !key.modifiers.control {
            let start = self.text[..self.cursor].rfind('\n').map_or(0, |i| i + 1);
            let column = self.text[start..self.cursor].chars().count();
            let target_start = if key.key == "up" {
                start.checked_sub(1).map(|end| self.text[..end].rfind('\n').map_or(0, |i| i + 1))
            } else {
                self.text[self.cursor..].find('\n').map(|end| self.cursor + end + 1)
            };
            if let Some(target_start) = target_start {
                let line = self.text[target_start..].split('\n').next().unwrap_or_default();
                let offset = line.char_indices().nth(column).map_or(line.len(), |(i, _)| i);
                return self.go(target_start + offset, key.modifiers.shift);
            }
            return FieldKey::Moved;
        }
        self.key(key, paste)
    }

    fn replace(&mut self, s: &str) {
        let r = self.selection();
        let s = if self.multiline {
            s.replace('\r', "")
        } else {
            s.replace(['\r', '\n'], " ")
        };
        if self.text[r.clone()] == s {
            self.cursor = r.start + s.len();
            self.anchor = self.cursor;
            return;
        }
        self.undo.push((self.text.clone(), self.cursor, self.anchor));
        if self.undo.len() > crate::UNDO_DEPTH { self.undo.remove(0); }
        self.redo.clear();
        self.text.replace_range(r.clone(), &s);
        self.cursor = r.start + s.len();
        self.anchor = self.cursor;
    }

    fn history_step(&mut self, undo: bool) -> bool {
        let (from, to) = if undo { (&mut self.undo, &mut self.redo) }
            else { (&mut self.redo, &mut self.undo) };
        let Some((text, cursor, anchor)) = from.pop() else { return false };
        to.push((self.text.clone(), self.cursor, self.anchor));
        if to.len() > crate::UNDO_DEPTH { to.remove(0); }
        self.text = text;
        self.cursor = cursor.min(self.text.len());
        self.anchor = anchor.min(self.text.len());
        true
    }

    fn go(&mut self, to: usize, extend: bool) -> FieldKey {
        self.cursor = to;
        if !extend {
            self.anchor = to;
        }
        FieldKey::Moved
    }

    /// Applies one keystroke; `paste` reads the clipboard for ⌘V.
    pub fn key(
        &mut self,
        key: &gpui::Keystroke,
        paste: impl FnOnce() -> Option<String>,
    ) -> FieldKey {
        let m = &key.modifiers;
        let (t, c, sel) = (&self.text, self.cursor, self.selection());
        let line_start = t[..c].rfind('\n').map_or(0, |n| n + 1);
        let line_end = t[c..].find('\n').map_or(t.len(), |n| c + n);
        match key.key.as_str() {
            "z" if m.platform => return if self.history_step(!m.shift) { FieldKey::Edited } else { FieldKey::Ignored },
            "enter" if m.shift && self.multiline => self.replace("\n"),
            "enter" => return FieldKey::Commit,
            "escape" => return FieldKey::Cancel,
            "backspace" | "delete" if !sel.is_empty() => self.replace(""),
            "backspace" => {
                let from = if m.alt {
                    prev_word(t, c)
                } else if m.platform {
                    line_start
                } else {
                    prev_char(t, c)
                };
                self.anchor = from;
                self.replace("");
            }
            "delete" => {
                self.anchor = if m.alt {
                    next_word(t, c)
                } else {
                    next_char(t, c)
                };
                self.replace("");
            }
            "left" if m.alt => return self.go(prev_word(t, c), m.shift),
            "right" if m.alt => return self.go(next_word(t, c), m.shift),
            "left" if m.platform => return self.go(line_start, m.shift),
            "right" if m.platform => return self.go(line_end, m.shift),
            "left" if !m.shift && !sel.is_empty() => return self.go(sel.start, false),
            "right" if !m.shift && !sel.is_empty() => return self.go(sel.end, false),
            "left" => return self.go(prev_char(t, c), m.shift),
            "right" => return self.go(next_char(t, c), m.shift),
            "home" | "up" => {
                return self.go(
                    if m.platform || key.key == "up" {
                        line_start
                    } else {
                        0
                    },
                    m.shift,
                );
            }
            "end" | "down" => {
                return self.go(
                    if m.platform || key.key == "down" {
                        line_end
                    } else {
                        t.len()
                    },
                    m.shift,
                );
            }
            "a" if m.platform => {
                self.select_all();
                return FieldKey::Moved;
            }
            "c" | "x" if m.platform => {
                let copied = t[sel].to_string();
                if key.key == "x" {
                    self.replace("");
                }
                return FieldKey::Copy(copied);
            }
            "v" if m.platform => match paste() {
                Some(s) => self.replace(&s),
                None => return FieldKey::Ignored,
            },
            _ if m.platform || m.control => return FieldKey::Ignored,
            _ => match key
                .key_char
                .as_deref()
                .filter(|c| !c.chars().any(char::is_control))
            {
                Some(ch) => self.replace(ch),
                None => return FieldKey::Ignored,
            },
        }
        FieldKey::Edited
    }
}

/// New caption words for `text`: words that survive the edit keep their times (longest common subsequence),
/// and each run of changed words shares the span of the words it replaced, evenly.
pub fn retime_words(
    old: &[plastic_core::model::Word],
    len: Time,
    text: &str,
) -> Vec<plastic_core::model::Word> {
    retime_caption_words(old, len, text, false)
}

pub(crate) fn retime_caption_words(
    old: &[plastic_core::model::Word],
    len: Time,
    text: &str,
    keep_replacement_spans: bool,
) -> Vec<plastic_core::model::Word> {
    let new: Vec<&str> = text.split_whitespace().collect();
    let (n, m) = (old.len(), new.len());
    let mut lcs = vec![vec![0usize; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            lcs[i][j] = if old[i].text == new[j] {
                lcs[i + 1][j + 1] + 1
            } else {
                lcs[i + 1][j].max(lcs[i][j + 1])
            };
        }
    }
    // kept[j] = old index that new word j keeps its timing from.
    let mut kept: Vec<Option<usize>> = vec![None; m];
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if old[i].text == new[j] && lcs[i][j] == lcs[i + 1][j + 1] + 1 {
            kept[j] = Some(i);
            i += 1;
            j += 1;
        } else if lcs[i + 1][j] >= lcs[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    loop {
        // A changed run spans from the previous kept word's end to the next kept word's start.
        let mut words = Vec::with_capacity(m);
        let mut empty_run = None;
        let mut j = 0;
        while j < m {
            if let Some(i) = kept[j] {
                words.push(old[i].clone());
                j += 1;
                continue;
            }
            let run_start = j;
            while j < m && kept[j].is_none() {
                j += 1;
            }
            let previous = run_start.checked_sub(1).and_then(|p| kept[p]);
            let next = kept.get(j).copied().flatten();
            let replaced = &old[previous.map_or(0, |i| i + 1)..next.unwrap_or(n)];
            if keep_replacement_spans && replaced.len() == j - run_start {
                words.extend(replaced.iter().zip(&new[run_start..j]).map(|(word, text)| {
                    plastic_core::model::Word { text: (*text).into(), ..word.clone() }
                }));
                continue;
            }
            let from = previous.map_or(0_i128, |i| old[i].end.0 as i128);
            let to = next.map_or(len.0 as i128, |i| old[i].start.0 as i128);
            let count = (j - run_start) as i128;
            if to - from < count {
                empty_run = Some((run_start, j));
                break;
            }
            for (k, w) in new[run_start..j].iter().enumerate() {
                let k = k as i128;
                words.push(plastic_core::model::Word {
                    text: (*w).into(),
                    start: Time((from + (to - from) * k / count) as i64),
                    end: Time((from + (to - from) * (k + 1) / count) as i64),
                });
            }
        }
        let Some((run_start, run_end)) = empty_run else {
            return words;
        };
        // No room between unchanged neighbours: the run shares a neighbour's span instead.
        if let Some(p) = run_start.checked_sub(1) {
            kept[p] = None;
        } else {
            kept[run_end] = None;
        }
    }
}

/// Copied items with the id of the track each came from.
pub type Clip = Vec<(String, plastic_core::model::Item)>;

pub fn copy_items(project: &Project, ids: &[String]) -> Clip {
    ids.iter()
        .filter_map(|id| ops::find(project, id))
        .map(|(t, i)| {
            (
                project.tracks[t].id.clone(),
                project.tracks[t].items[i].clone(),
            )
        })
        .collect()
}

/// Inserts copies of `clip` on their tracks, the earliest at `at`, keeping every relative time offset.
pub fn paste_op(project: &Project, clip: &Clip, at: Time) -> Option<Op> {
    // Keep the clipboard's original time origin even when a locked destination forces us to
    // omit its item. Otherwise the remaining items silently shift relative to one another.
    let earliest = clip.iter().map(|(_, item)| item.start).min()?;
    let shift = at.0.checked_sub(earliest.0)?;
    let ops: Option<Vec<Op>> = clip
        .iter()
        .filter(|(track, _)| project.tracks.iter().any(|t| &t.id == track && !t.locked))
        .map(|(track, item)| {
            let mut item = item.clone();
            item.start = Time(item.start.0.checked_add(shift)?);
            item.end = Time(item.end.0.checked_add(shift)?);
            item.id = String::new();
            Some(Op::Insert {
                track: track.clone(),
                item: Box::new(item),
            })
        })
        .collect();
    let ops = ops?;
    (!ops.is_empty()).then_some(Op::Batch { ops })
}

/// Copies of the selection placed right after it, on the same tracks.
pub fn duplicate_op(project: &Project, ids: &[String]) -> Option<Op> {
    let editable_ids: Vec<_> = ids
        .iter()
        .filter(|id| !track_locked(project, id))
        .cloned()
        .collect();
    let clip = copy_items(project, &editable_ids);
    let end = clip.iter().map(|(_, i)| i.end).max()?;
    paste_op(project, &clip, end)
}

pub(crate) fn cut_op(project: &Project, ids: &[String]) -> Option<Op> {
    let ops: Vec<_> = ids
        .iter()
        .filter(|id| !track_locked(project, id))
        .map(|item| Op::Delete { item: item.clone() })
        .collect();
    (!ops.is_empty()).then_some(Op::Batch { ops })
}

/// The new clips when `op` only adds clips: a paste or a duplicate selects its copies.
pub(crate) fn added_items(before: &Project, after: &Project, op: &Op) -> Option<std::collections::BTreeSet<String>> {
    let Op::Batch { ops } = op else { return None };
    if !ops.iter().any(|op| matches!(op, Op::Insert { .. }))
        || !ops.iter().all(|op| matches!(op, Op::Insert { .. } | Op::AddTrack { .. }))
    {
        return None;
    }
    let old: std::collections::BTreeSet<_> = before.tracks.iter().flat_map(|track| &track.items).map(|item| &item.id).collect();
    Some(after.tracks.iter().flat_map(|track| &track.items).map(|item| &item.id)
        .filter(|id| !old.contains(id)).cloned().collect())
}

const ALL_LOCKED: &str = "These clips are on a locked track.";

/// Deletes the clips on unlocked tracks. Also returns how many locked clips stay.
pub(crate) fn delete_selection(project: &Project, ids: &[String]) -> Result<(Op, usize), &'static str> {
    let locked = ids.iter().filter(|id| track_locked(project, id)).count();
    cut_op(project, ids).map(|op| (op, locked)).ok_or(ALL_LOCKED)
}

/// Splits every selected clip on an unlocked track that `at` falls inside.
pub(crate) fn split_selection(project: &Project, ids: &[String], at: Time) -> Result<Op, &'static str> {
    let under: Vec<_> = ids.iter().filter(|id| ops::find(project, id).is_some_and(|(t, i)| {
        let item = &project.tracks[t].items[i];
        item.start < at && at < item.end
    })).collect();
    if under.is_empty() { return Err("No selected clip is under the playhead."); }
    let ops: Vec<_> = under.into_iter().filter(|id| !track_locked(project, id))
        .map(|item| Op::Split { item: item.clone(), at }).collect();
    if ops.is_empty() { Err(ALL_LOCKED) } else { Ok(Op::Batch { ops }) }
}

/// Splits a clip at every marker inside it, last first because the left piece keeps the clip's id.
pub(crate) fn split_at_markers_op(project: &Project, id: &str) -> Option<Op> {
    let (t, i) = ops::find(project, id).filter(|(t, _)| !project.tracks[*t].locked)?;
    let item = &project.tracks[t].items[i];
    let frame = Time::of_frame(1, project.canvas.fps);
    let mut times: Vec<_> = project.markers.iter().map(|marker| marker.at).collect();
    times.sort_unstable();
    let mut cuts: Vec<Time> = Vec::new();
    for at in times {
        if at - cuts.last().copied().unwrap_or(item.start) > frame && item.end - at > frame { cuts.push(at); }
    }
    (!cuts.is_empty()).then(|| Op::Batch {
        ops: cuts.into_iter().rev().map(|at| Op::Split { item: id.to_owned(), at }).collect(),
    })
}

/// Replaces the effects, grade, opacity, blend, blur and corners of `ids` with those of `source`.
/// What belongs to one clip stays: position, crop, keyframes, transitions, mattes, pins and mask tracking.
/// Also returns how many clips change.
pub(crate) fn paste_effects_op(project: &Project, source: &plastic_core::model::Item, ids: &[String]) -> Option<(Op, usize)> {
    use crate::fx_inspector::{Root, fx_json};
    use serde_json::json;
    const OWN: [&str; 2] = ["pin", "trackMatte"];
    let look = crate::panels::look_of(source)?;
    let mut fx = fx_json(source, Root::Look)?.1;
    let effects = fx.as_object_mut()?;
    effects.retain(|name, _| !OWN.contains(&name.as_str()));
    if let Some(mask) = effects.get_mut("mask").and_then(serde_json::Value::as_object_mut) { mask.remove("track"); }
    if let Some(window) = effects.get_mut("secondary").and_then(|secondary| secondary.get_mut("window")?.as_object_mut()) { window.remove("track"); }
    if let Some(shake) = effects.get_mut("shake").and_then(serde_json::Value::as_object_mut) { shake.remove("offset"); }
    let mut ops = Vec::new();
    let mut clips = 0;
    for item in project.tracks.iter().filter(|track| !track.locked).flat_map(|track| &track.items)
        .filter(|item| ids.contains(&item.id))
    {
        let Some((_, old)) = fx_json(item, Root::Look) else { continue };
        clips += 1;
        let patch = |look: serde_json::Value| Op::Patch { item: item.id.clone(), set: json!({"look": look}) };
        // A patch merges objects, so clear the old effects first.
        let cleared: serde_json::Map<_, _> = old.as_object()?.keys().filter(|name| !OWN.contains(&name.as_str()))
            .map(|name| (name.clone(), serde_json::Value::Null)).collect();
        ops.push(patch(json!({"fx": cleared})));
        ops.extend(crate::panels::paste_grade(look, item));
        ops.push(patch(json!({"fx": fx, "opacity": look.opacity, "blend": look.blend, "blur": look.blur, "radius_px": look.radius_px})));
    }
    (clips > 0).then_some((Op::Batch { ops }, clips))
}

pub(crate) fn count(n: usize, one: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {one}s") }
}

impl Preview {
    pub fn ask(
        &mut self,
        label: &'static str,
        current: &str,
        item: String,
        make: impl Fn(String) -> DialogEdit + 'static,
    ) {
        self.ask_checked(label, current, item, None, make);
    }

    pub fn ask_checked(
        &mut self,
        label: &'static str,
        current: &str,
        item: String,
        validate: Option<PromptGuard>,
        make: impl Fn(String) -> DialogEdit + 'static,
    ) {
        self.prompt = Some(Prompt {
            label,
            field: TextField::new(current, false),
            item,
            edit: PromptEdit::Dialog { validate, make: Box::new(make) },
        });
    }

    pub(crate) fn search_title_fonts(&mut self, item: String, mut families: Vec<String>) {
        families.retain(|name| !name.starts_with('.'));
        self.prompt = Some(Prompt { label: "Search fonts…", field: TextField::new("", false),
            item, edit: PromptEdit::Font(FontSearch { families, selected: 0, targets: self.selection_ids() }) });
    }

    pub(crate) fn ask_lut_path(&mut self, item: String) {
        self.prompt = Some(Prompt { label: "Path to a .cube file", field: TextField::new("", false),
            item, edit: PromptEdit::Lut });
    }

    pub(crate) fn ask_style_color(&mut self, label: &'static str, current: &str, item: String, path: &'static [&'static str]) {
        let Some((track, index)) = ops::find(&self.project, &item) else { return };
        let original = self.project.tracks[track].items[index].clone();
        let shown = Color::from_hex(current).unwrap_or(Color([255, 255, 255, 255]));
        self.prompt = Some(Prompt { label, field: TextField::new(current, false), item,
            edit: PromptEdit::Color(Box::new(ColorPrompt { original, path, format: Format::Hex, alpha: shown.0[3], hue: shown.hsl().0, sample: None })) });
    }

    pub(crate) fn poll_color_sample(&mut self) -> bool {
        let Some(Prompt { field, edit: PromptEdit::Color(edit), .. }) = &mut self.prompt else { return false };
        match edit.sample.as_ref().map(Receiver::try_recv) {
            Some(Ok(color)) => {
                edit.sample = None;
                if let Some(color) = color {
                    edit.hue = color.hsl().0;
                    let mut text = field.text.clone();
                    edit.fill(color, &mut text);
                    field.replace_all(&text);
                }
                true
            }
            Some(Err(std::sync::mpsc::TryRecvError::Disconnected)) => { edit.sample = None; true }
            _ => false,
        }
    }

    pub fn prompt_key(&mut self, key: &gpui::Keystroke, cx: &mut Context<Self>) {
        let Some(p) = &mut self.prompt else { return };
        if let PromptEdit::Font(fonts) = &mut p.edit
            && matches!(key.key.as_str(), "up" | "down")
        {
            let end = fonts.matches(&p.field.text).len().saturating_sub(1);
            fonts.selected = if key.key == "up" { fonts.selected.saturating_sub(1) }
                else { (fonts.selected + 1).min(end) };
            return;
        }
        let action = prompt_input(&mut p.field, key, || {
            crate::text_commands::paste(cx)
        });
        match action {
            PromptKey::Edited => {
                if let PromptEdit::Font(fonts) = &mut p.edit {
                    fonts.selected = 0;
                }
            }
            PromptKey::Copy(text) => {
                if let PromptEdit::Font(fonts) = &mut p.edit { fonts.selected = 0; }
                crate::text_commands::copy(cx, text);
            }
            PromptKey::Cancel => self.prompt = None,
            PromptKey::Submit => self.submit_prompt(None),
            PromptKey::Ignored => {}
        }
    }

    pub fn submit_prompt(&mut self, replacement: Option<String>) {
        if let Some(mut p) = self.prompt.take() {
            if let PromptEdit::Font(fonts) = &p.edit {
                if self.selected.as_deref() != Some(&p.item)
                    || !fonts.targets_current(&self.project, &self.selection_ids())
                {
                    self.note = Some("The selected title changed while the font search was open.".into());
                    return;
                }
                let query = replacement.as_deref().unwrap_or(&p.field.text);
                let selected = if replacement.is_some() { 0 } else { fonts.selected };
                if let Some((path, patch)) = fonts.choice(query, selected) {
                    self.edit_inspector_property(&p.item, path, patch);
                } else {
                    if let Some(query) = replacement {
                        p.field.replace_all(&query);
                        if let PromptEdit::Font(fonts) = &mut p.edit { fonts.selected = 0; }
                    }
                    self.prompt = Some(p);
                }
                return;
            }
            if !prompt_target_current(&p, &self.project) {
                self.note = Some("edit refused: its target changed while the prompt was open".into());
                return;
            }
            if let PromptEdit::Color(edit) = &p.edit {
                if self.selected.as_deref() != Some(p.item.as_str()) {
                    self.note = Some("The selected color target changed while the picker was open.".into());
                    return;
                }
                let text = replacement.as_deref().unwrap_or(&p.field.text);
                let hex = if text.trim().is_empty() { Some(String::new()) }
                    else { edit.format.parse(text, edit.alpha).map(Color::hex) };
                if let Some(hex) = hex && let Some(set) = crate::u6d_picker::style_color_patch(edit.path, &hex) {
                    self.edit_inspector_property(&p.item, edit.path, set);
                } else {
                    self.note = Some(format!("Enter a valid {} color.", edit.format.label()));
                    self.prompt = Some(p);
                }
                return;
            }
            let text = replacement.unwrap_or(p.field.text);
            match p.edit {
                PromptEdit::Dialog { make, .. } => self.apply_edit(p.item, make(text)),
                PromptEdit::Lut => self.import_inspector_lut(&p.item, &text),
                PromptEdit::Color(_) | PromptEdit::Font(_) => unreachable!(),
            }
        }
    }

    pub fn close_key(&mut self, key: &str, window: &mut gpui::Window) {
        if self.close_prompt == ClosePrompt::Saving && matches!(key, "enter" | "return") {
            return;
        }
        let mut deferred = false;
        let Some(close) = close_step(key, || {
            let checking = self.graphic_edit.is_some();
            self.close_prompt = ClosePrompt::Saving;
            self.save(false);
            deferred = !checking && self.graphic_edit.is_some();
            self.close_prompt == ClosePrompt::Saved
        }) else {
            return;
        };
        if !deferred {
            self.close_prompt = ClosePrompt::Editing;
        }
        if close {
            window.remove_window();
        }
    }

    pub fn close_prompt(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        if !self.close_prompt.visible() {
            return div().into_any_element();
        }
        let action = |button: gpui::Stateful<gpui::Div>, id, key, hint| {
            self.chrome.measured.target(button.h(px(32.)), id)
                .tooltip(t::tip(hint))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.close_key(key, window);
                    cx.notify();
                }))
        };
        div().absolute().inset_0().occlude().bg(gpui::rgba(0x00000099))
            .flex().items_center().justify_center()
            .child(div().w(px(388.)).p(px(20.)).rounded(px(t::LG))
                .border_1().border_color(gpui::rgba(t::BORDER_STRONG)).bg(rgb(t::DIALOG))
                .child(crate::chrome::heading("Save changes before closing?"))
                .child(div().pt(px(t::SM)).text_color(rgb(t::SECONDARY))
                    .child("Your edits will be lost if you close without saving."))
                .child(crate::chrome::flex_row().justify_end().pt(px(t::XL))
                    .child(action(panels::button("close_keep", "Keep editing"), "close_keep", "escape", "Keep editing (Esc)"))
                    .child(action(panels::button("close_discard", "Discard"), "close_discard", "d", "Discard (D)").text_color(rgb(0xf1adad)))
                    .child(action(close_save_button(), "close_save", "return", "Save (Return)"))))
            .into_any_element()
    }

    pub fn prompt_bar(&self, cx: &Context<Self>) -> gpui::AnyElement {
        let Some(p) = &self.prompt else {
            return div().into_any_element();
        };
        let mut field = div()
            .px_1()
            .min_w(px(240.))
            .bg(rgb(t::RAISED))
            .child(p.field.text.clone());
        if !p.field.selection().is_empty() {
            field = field.bg(rgb(t::ACCENT));
        }
        let input = panels::row()
            .px_3()
            .h(px(32.))
            .flex_none()
            .bg(rgb(t::DIALOG))
            .text_size(t::ui(t::BODY))
            .child(p.label)
            .child(field.child("▏"))
            .child(if matches!(&p.edit, PromptEdit::Font(_)) { "↑ ↓ selects · Return applies · Esc cancels" } else { "Return applies · Esc cancels" });
        if let PromptEdit::Color(edit) = &p.edit {
            return self.color_prompt_bar(input, p, edit, cx);
        }
        let PromptEdit::Font(fonts) = &p.edit else { return input.into_any_element() };
        let matches = fonts.matches(&p.field.text);
        let first = fonts.selected.saturating_sub(2).min(matches.len());
        let results = &matches[first..matches.len().min(first + 5)];
        let mut hints = crate::chrome::flex_row().px_3().pb_2();
        if results.is_empty() {
            hints = hints.child(div().text_color(rgb(t::SECONDARY)).child("No matching fonts"));
        }
        for (index, family) in results.iter().enumerate() {
            let selected = first + index == fonts.selected;
            hints = hints.child(div().px_2().truncate().rounded(px(t::XS))
                .when(selected, |hint| hint.bg(rgb(t::ACCENT)))
                .child((*family).to_owned()));
        }
        div().flex_none().bg(rgb(t::DIALOG)).child(input)
            .child(hints)
            .into_any_element()
    }

    fn color_prompt_bar(&self, input: gpui::Div, p: &Prompt, edit: &ColorPrompt, cx: &Context<Self>) -> gpui::AnyElement {
        use crate::chrome::{flex_row, text_button};
        let control = |id, label| t::keyboard_button(text_button(id, label));
        let current = edit.displayed(&p.field.text);
        let (h, s, l) = current.hsl();
        let hue = if s == 0. { edit.hue } else { h };
        let mut formats = flex_row().flex_wrap().gap(px(t::XS)).child("Color format");
        for format in Format::ALL {
            formats = formats.child(self.chrome.measured.editor_action(
                control(format.label(), format.label()).when(format == edit.format, |b| b.bg(rgb(t::ACCENT))),
                format!("picker_format_{}", format.label()), cx, move |this, window, cx| {
                    if let Some(Prompt { field, edit: PromptEdit::Color(edit), .. }) = &mut this.prompt {
                        if let Some(color) = edit.format.parse(&field.text, edit.alpha) {
                            edit.format = format;
                            let mut text = field.text.clone();
                            edit.fill(color, &mut text);
                            field.replace_all(&text);
                        } else if field.text.trim().is_empty() {
                            edit.format = format;
                        }
                        field.select_all();
                    }
                    window.focus(&this.focus);
                    cx.notify();
                }));
        }
        if cfg!(target_os = "macos") && !self.no_activate {
            formats = formats.child(self.chrome.measured.editor_action(
                control("sample-color", if edit.sample.is_some() { "Sampling…" } else { "Sample color from screen" }),
                "picker_sample", cx, |this, window, cx| {
                    if let Some(Prompt { edit: PromptEdit::Color(edit), .. }) = &mut this.prompt && edit.sample.is_none() {
                        edit.sample = crate::u6d_picker::sample_screen(window.is_window_active(), this.no_activate);
                    }
                    cx.notify();
                }));
        }
        let mut swatches = flex_row().flex_wrap().gap(px(t::XS)).child("Preset colors");
        for (name, color) in SWATCHES {
            swatches = swatches.child(self.color_swatch(control(name, "").size(px(26.)), name, color, color, Some(color.hsl().0), cx));
        }
        let mut hues = flex_row().flex_wrap().gap(px(t::XS)).child("Hue");
        for n in 0usize..12 {
            let hue = n as f32 * 30.;
            let swatch = Color::from_hsl(hue, 1., 0.5, 255);
            let color = Color::from_hsl(hue, if s == 0. { 1. } else { s }, if l == 0. || l == 1. { 0.5 } else { l }, current.0[3]);
            hues = hues.child(self.color_swatch(t::keyboard_button(div().id(("picker-hue", n)).size(px(22.))),
                &format!("Hue {hue:.0}°"), swatch, color, Some(hue), cx));
        }
        let mut tones = flex_row().flex_wrap().gap(px(t::XS)).child("Saturation and lightness");
        for sat in 0usize..=4 {
            for light in 1..=3 {
                let color = Color::from_hsl(hue, sat as f32 / 4., light as f32 / 4., current.0[3]);
                tones = tones.child(self.color_swatch(t::keyboard_button(div().id(("picker-tone", sat * 4 + light)).size(px(22.))),
                    &format!("Saturation {}%, lightness {}%", sat * 25, light * 25), color, color, None, cx));
            }
        }
        div().flex_none().bg(rgb(t::DIALOG)).child(input)
            .child(div().flex().flex_col().gap(px(t::XS)).px_3().pb_2().children([formats, swatches, hues, tones]))
            .into_any_element()
    }

    fn color_swatch(&self, button: gpui::Stateful<gpui::Div>, name: &str, swatch: Color, color: Color,
        hue: Option<f32>, cx: &Context<Self>) -> gpui::Stateful<gpui::Div> {
        let [r, g, b, _] = swatch.0;
        self.chrome.measured.editor_action(button.cursor_pointer().rounded(px(t::XS))
            .bg(rgb(u32::from_be_bytes([0, r, g, b]))).tooltip(t::tip(name.to_owned())),
            format!("picker_{name}"), cx, move |this, window, cx| {
                if let Some(Prompt { field, edit: PromptEdit::Color(edit), .. }) = &mut this.prompt {
                    if let Some(hue) = hue { edit.hue = hue; }
                    let mut text = field.text.clone();
                    edit.fill(color, &mut text);
                    field.replace_all(&text);
                }
                window.focus(&this.focus);
                cx.notify();
            })
    }

    pub fn copy_selection(&mut self) {
        self.clipboard = copy_items(&self.project, &self.selection_ids());
        self.note = Some(format!("Copied {}", count(self.clipboard.len(), "clip")));
    }

    pub(crate) fn paste_effects(&mut self, ids: &[String]) {
        let Some((_, source)) = self.clipboard.first() else {
            self.note = Some("Copy a clip first, then paste its effects.".into());
            return;
        };
        if crate::fx_inspector::fx_json(source, crate::fx_inspector::Root::Look).is_none() {
            self.note = Some("Copy a video or image clip first, then paste its effects.".into());
            return;
        }
        let name = source.name.clone();
        let Some((op, clips)) = paste_effects_op(&self.project, source, ids) else {
            self.note = Some("Select a video or image clip on an unlocked track.".into());
            return;
        };
        self.edit_with_selection(op, true);
        self.note.get_or_insert(format!("Effects from \"{name}\" pasted to {}", count(clips, "clip")));
    }

    pub(crate) fn split_at_markers(&mut self, id: &str) {
        let Some(op) = split_at_markers_op(&self.project, id) else { return };
        let pieces = if let Op::Batch { ops } = &op { ops.len() + 1 } else { 0 };
        self.edit_with_selection(op, true);
        self.note.get_or_insert(format!("Split into {pieces} clips at markers"));
    }

    pub(crate) fn split_selection_at(&mut self, at: Time) {
        match split_selection(&self.project, &self.selection_ids(), at) {
            Ok(op) => self.edit(op),
            Err(note) => self.note = Some(note.into()),
        }
    }

    pub(crate) fn delete_selection(&mut self) {
        let ids = self.selection_ids();
        match delete_selection(&self.project, &ids) {
            Ok((op, kept)) => {
                self.edit(op);
                if kept > 0 && self.note.is_none() {
                    self.note = Some(format!("Deleted {}. {} {} kept.", count(ids.len() - kept, "clip"),
                        count(kept, "locked clip"), if kept == 1 { "was" } else { "were" }));
                }
            }
            Err(note) => self.note = Some(note.into()),
        }
    }

    pub fn cut_selection(&mut self) {
        self.copy_selection();
        let ids = self.selection_ids();
        match cut_op(&self.project, &ids) {
            Some(op) => self.edit(op),
            None if !ids.is_empty() => self.note = Some(ALL_LOCKED.into()),
            None => {}
        }
    }

    pub fn paste(&mut self) {
        match paste_op(&self.project, &self.clipboard, self.playhead()) {
            Some(op) => self.edit(op),
            None => self.note = Some("Nothing to paste. Copy a clip first.".into()),
        }
    }

    pub fn duplicate_selection(&mut self) {
        if let Some(op) = duplicate_op(&self.project, &self.selection_ids()) {
            self.edit(op);
        }
    }

    pub fn selection_ids(&self) -> Vec<String> {
        if self.selection.is_empty() {
            self.selected.iter().cloned().collect()
        } else {
            self.selection.iter().cloned().collect()
        }
    }

    pub fn select_all_items(&mut self) {
        self.layout_track = None;
        self.selection = self.project.tracks.iter()
            .flat_map(|track| track.items.iter().map(|item| item.id.clone()))
            .collect();
        if self.selected.as_ref().is_none_or(|id| !self.selection.contains(id)) {
            self.selected = self.selection.iter().next().cloned();
        }
    }

    pub fn select_item(&mut self, id: String, extend: bool, range: bool) {
        self.layout_track = None;
        if range {
            if let Some(anchor) = self
                .selected
                .as_deref()
                .and_then(|s| ops::find(&self.project, s))
                && let Some(hit) = ops::find(&self.project, &id)
            {
                for (ti, track) in self.project.tracks.iter().enumerate() {
                    for (ii, item) in track.items.iter().enumerate() {
                        if (ti, ii) >= anchor.min(hit) && (ti, ii) <= anchor.max(hit) {
                            self.selection.insert(item.id.clone());
                        }
                    }
                }
            }
        } else if extend {
            if !self.selection.remove(&id) {
                self.selection.insert(id.clone());
            }
        } else if !self.selection.contains(&id) {
            self.selection.clear();
            self.selection.insert(id.clone());
        }
        self.selected = if self.selection.contains(&id) {
            Some(id)
        } else {
            self.selection.iter().next().cloned()
        };
    }

    pub fn nudge_selection(&mut self, direction: i64) {
        if let Some(op) = move_selection(
            &self.project,
            &self.selection_ids(),
            Time(Time::of_frame(1, self.fps).0 * direction),
        ) {
            self.edit(op);
        }
    }

    pub fn track_action(&mut self, row: usize, action: &str) {
        let Some(t) = self.project.tracks.get(row) else {
            return;
        };
        let id = t.id.clone();
        if action == "rename" {
            let current = t.name.clone();
            self.ask("Track name", &current, id, DialogEdit::TrackName);
            return;
        }
        self.edit(Op::SetTrack {
            track: id,
            name: None,
            muted: (action == "mute").then_some(!t.muted),
            solo: (action == "solo").then_some(!t.solo),
            locked: (action == "lock").then_some(!t.locked),
            visible: (action == "hide").then_some(!t.visible),
            index: match action {
                "up" => Some(row.saturating_sub(1)),
                "down" => Some((row + 1).min(self.project.tracks.len() - 1)),
                _ => None,
            },
        });
    }

    pub fn add_track(&mut self, kind: TrackKind) {
        let name = match kind {
            TrackKind::Audio => "Audio",
            TrackKind::Caption => "Captions",
            TrackKind::Adjustment => "Adjustment",
            TrackKind::Layout => "Layout",
            TrackKind::Video => "Video",
        };
        let id = (1..)
            .map(|n| format!("track-{n}"))
            .find(|id| self.project.tracks.iter().all(|t| &t.id != id))
            .expect("fresh track id");
        self.edit(Op::AddTrack {
            id,
            name: name.into(),
            kind,
            index: usize::MAX,
        });
    }

    pub fn add_marker(&mut self) {
        let id = (1..)
            .map(|n| format!("marker-{n}"))
            .find(|id| self.project.markers.iter().all(|m| &m.id != id))
            .expect("fresh marker id");
        self.edit(Op::Marker {
            marker: Marker {
                name: format!("Marker {}", self.project.markers.len() + 1),
                id,
                at: self.playhead(),
            },
        });
    }

    pub fn jump_marker(&mut self, forward: bool) {
        let at = self.playhead();
        let target = if forward {
            self.project
                .markers
                .iter()
                .filter(|m| m.at > at)
                .map(|m| m.at)
                .min()
        } else {
            self.project
                .markers
                .iter()
                .filter(|m| m.at < at)
                .map(|m| m.at)
                .max()
        };
        match target {
            Some(at) => self.seek(at.frame_ceil(self.fps)),
            None => self.note = Some("No more markers in this direction.".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejected_close_save_does_not_close_after_a_disk_reload_clears_dirty() {
        let mut prompt = ClosePrompt::Saving;
        assert!(!prompt.settle(true));
        assert!(prompt.visible());
        assert!(!prompt.settle(false), "cancelled revision check closed the editor");
        assert!(!prompt.visible());

        let mut prompt = ClosePrompt::Saving;
        prompt.saved();
        assert!(prompt.settle(false), "successful save did not close the editor");
        let mut prompt = ClosePrompt::Editing;
        prompt.saved();
        assert!(!prompt.settle(false), "save completed after Keep editing");
    }

    #[test]
    fn close_prompt_builds_its_save_control_without_duplicate_gpui_styles() {
        let _save = close_save_button();
    }

    #[test]
    fn close_prompt_saves_discards_or_keeps_editing() {
        let mut saves = 0;
        assert_eq!(close_step("return", || { saves += 1; true }), Some(true));
        assert_eq!(close_step("enter", || { saves += 1; false }), Some(false));
        assert_eq!(saves, 2);
        let never = || -> bool { panic!("only Return saves") };
        assert_eq!(close_step("d", never), Some(true));
        assert_eq!(close_step("escape", never), Some(false));
        assert_eq!(close_step("x", never), None);
    }

    fn key(s: &str) -> gpui::Keystroke {
        let mut k = gpui::Keystroke::parse(s).unwrap();
        if k.key == "space" {
            k.key_char = Some(" ".into());
        } else if !k.modifiers.platform && k.key.chars().count() == 1 {
            k.key_char = Some(if k.modifiers.shift {
                k.key.to_uppercase()
            } else {
                k.key.clone()
            });
        }
        k
    }

    #[test]
    fn text_field_moves_by_word_selects_and_edits() {
        let mut f = TextField::new("hello big world", true);
        let press = |f: &mut TextField, s: &str| f.key(&key(s), || Some("X\nY".into()));
        assert_eq!(press(&mut f, "alt-left"), FieldKey::Moved);
        assert_eq!(f.cursor, 10);
        press(&mut f, "alt-left");
        assert_eq!(f.cursor, 6);
        press(&mut f, "alt-shift-right");
        assert_eq!(f.selection(), 6..9);
        assert_eq!(press(&mut f, "cmd-x"), FieldKey::Copy("big".into()));
        assert_eq!(f.text, "hello  world");
        press(&mut f, "backspace");
        press(&mut f, "cmd-v");
        assert_eq!(f.text, "helloX\nY world");
        press(&mut f, "home");
        press(&mut f, "delete");
        press(&mut f, "end");
        press(&mut f, "shift-enter");
        press(&mut f, "shift-z");
        assert_eq!(f.text, "elloX\nY world\nZ");
        press(&mut f, "cmd-a");
        assert_eq!(press(&mut f, "cmd-c"), FieldKey::Copy(f.text.clone()));
        press(&mut f, "q");
        assert_eq!((f.text.as_str(), f.cursor), ("q", 1));
        assert_eq!(press(&mut f, "enter"), FieldKey::Commit);
        assert_eq!(press(&mut f, "escape"), FieldKey::Cancel);
        // One-line fields (captions) turn pasted newlines into spaces; Shift+Return commits.
        let mut c = TextField::new("", false);
        c.key(&key("cmd-v"), || Some("a\nb".into()));
        assert_eq!(c.text, "a b");
        assert_eq!(c.key(&key("shift-enter"), || None), FieldKey::Commit);
    }

    #[test]
    fn edit_menu_shortcuts_use_text_history_and_selection_through_the_field_key_path() {
        let mut field = TextField::new("hello world", false);
        let press = |field: &mut TextField, chord: &str| field.key(&key(chord), || Some("Paste proof".into()));
        assert_eq!(press(&mut field, "cmd-a"), FieldKey::Moved);
        assert_eq!(press(&mut field, "cmd-c"), FieldKey::Copy("hello world".into()));
        assert_eq!(field.text, "hello world");
        assert_eq!(press(&mut field, "cmd-x"), FieldKey::Copy("hello world".into()));
        assert_eq!(field.text, "");
        assert_eq!(press(&mut field, "cmd-z"), FieldKey::Edited);
        assert_eq!(field.text, "hello world");
        assert_eq!(press(&mut field, "cmd-shift-z"), FieldKey::Edited);
        assert_eq!(field.text, "");
        assert_eq!(press(&mut field, "cmd-v"), FieldKey::Edited);
        assert_eq!(field.text, "Paste proof");
        assert_eq!(press(&mut field, "cmd-y"), FieldKey::Ignored);
    }

    fn words(spec: &[(&str, i64, i64)]) -> Vec<plastic_core::model::Word> {
        spec.iter()
            .map(|(t, s, e)| plastic_core::model::Word {
                text: (*t).into(),
                start: Time(*s),
                end: Time(*e),
            })
            .collect()
    }

    #[test]
    fn caption_edit_keeps_unchanged_word_times_and_spreads_changed_runs() {
        let old = words(&[
            ("one", 0, 10),
            ("two", 10, 20),
            ("three", 20, 30),
            ("four", 40, 50),
        ]);
        let len = Time(60);
        // A replaced word takes the replaced word's span (here up to the next kept word).
        assert_eq!(
            retime_words(&old, len, "one two tree four"),
            words(&[
                ("one", 0, 10),
                ("two", 10, 20),
                ("tree", 20, 40),
                ("four", 40, 50)
            ])
        );
        // Two separate edits: the words between keep their times.
        assert_eq!(
            retime_words(&old, len, "ONE two three FOUR")[1..3],
            old[1..3]
        );
        // An insertion splits the gap it lands in.
        assert_eq!(
            retime_words(&old, len, "one two three and four")[3],
            words(&[("and", 30, 40)])[0]
        );
        // No room between touching neighbours: the run shares the previous word's span.
        assert_eq!(
            retime_words(&old, len, "one new two three four")[..2],
            words(&[("one", 0, 5), ("new", 5, 10)])[..]
        );
        // No timings yet: the whole caption is shared evenly.
        assert_eq!(
            retime_words(&[], Time(30), "a b c"),
            words(&[("a", 0, 10), ("b", 10, 20), ("c", 20, 30)])
        );
    }

    #[test]
    fn replacement_words_partition_a_large_caption_without_wrapping() {
        assert_eq!(
            retime_words(&[], Time(i64::MAX), "a b c"),
            words(&[
                ("a", 0, 3_074_457_345_618_258_602),
                ("b", 3_074_457_345_618_258_602, 6_148_914_691_236_517_204),
                ("c", 6_148_914_691_236_517_204, i64::MAX),
            ])
        );
    }

    #[test]
    fn paste_keeps_relative_offsets_and_duplicate_lands_after_the_selection() {
        let p: Project = serde_json::from_value(serde_json::json!({"id":"p","name":"p","canvas":{"width":1920,"height":1080,"fps":60,"sample_rate":48000},"media":{},"markers":[],"tracks":[
            {"id":"caps","name":"Captions","kind":"caption","visible":true,"muted":false,"locked":false,"solo":false,"items":[{"id":"cap","name":"Cap","start":100,"end":400,"type":"caption","text":"a b","style":{"preset":"classic","highlight":"#ffd23f"},"words":[{"text":"a","start":0,"end":100},{"text":"b","start":100,"end":300}]}]},
            {"id":"titles","name":"Titles","kind":"video","visible":true,"muted":false,"locked":false,"solo":false,"items":[{"id":"t","name":"T","start":200,"end":300,"type":"text","text":"Hi","style":{"font_size":96,"font_weight":700,"color":"#ffffff"},"look":{"transform":{"x":0,"y":0,"scale":1,"rotation":0},"opacity":1}}]}]})).unwrap();
        let clip = copy_items(&p, &["cap".into(), "t".into()]);
        let Some(Op::Batch { ops }) = paste_op(&p, &clip, Time(1000)) else {
            panic!()
        };
        let placed: Vec<_> = ops
            .iter()
            .map(|op| match op {
                Op::Insert { track, item } => (
                    track.as_str(),
                    item.start.0,
                    item.end.0,
                    item.content.clone(),
                ),
                _ => panic!(),
            })
            .collect();
        assert_eq!(
            (placed[0].0, placed[0].1, placed[0].2),
            ("caps", 1000, 1300)
        );
        assert_eq!(
            (placed[1].0, placed[1].1, placed[1].2),
            ("titles", 1100, 1200)
        );
        assert_eq!(
            placed[0].3, p.tracks[0].items[0].content,
            "word timings are item-relative and kept"
        );
        let Some(Op::Batch { ops }) = duplicate_op(&p, &["cap".into(), "t".into()]) else {
            panic!()
        };
        assert!(matches!(&ops[0], Op::Insert { item, .. } if item.start == Time(400)));
        let mut q = p.clone();
        ops::apply(&mut q, &Op::Batch { ops }).unwrap();
        assert_eq!(q.tracks.iter().map(|t| t.items.len()).sum::<usize>(), 4);
    }

    fn mixed_selection() -> (Project, [String; 2]) {
        let project = serde_json::from_value(serde_json::json!({
            "id":"p","name":"p","canvas":{"width":1920,"height":1080,"fps":60,"sample_rate":48000},"media":{},"markers":[],"tracks":[
                {"id":"open","name":"Open","kind":"video","visible":true,"muted":false,"locked":false,"solo":false,"items":[{"id":"a","name":"A","start":100,"end":200,"type":"text","text":"A","style":{"font_size":96,"font_weight":700,"color":"#fff"},"look":{"transform":{"x":0,"y":0,"scale":1,"rotation":0},"opacity":1}}]},
                {"id":"locked","name":"Locked","kind":"video","visible":true,"muted":false,"locked":true,"solo":false,"items":[{"id":"b","name":"B","start":0,"end":500,"type":"text","text":"B","style":{"font_size":96,"font_weight":700,"color":"#fff"},"look":{"transform":{"x":0,"y":0,"scale":1,"rotation":0},"opacity":1}}]}
            ]})).unwrap();
        (project, ["a".into(), "b".into()])
    }

    fn spans(project: &Project, track: usize) -> Vec<(i64, i64)> {
        project.tracks[track]
            .items
            .iter()
            .map(|i| (i.start.0, i.end.0))
            .collect()
    }

    #[test]
    fn paste_keeps_the_clipboard_origin_but_skips_a_locked_track() {
        let (mut p, ids) = mixed_selection();
        let clip = copy_items(&p, &ids);
        let op = paste_op(&p, &clip, Time(200)).unwrap();
        ops::apply(&mut p, &op).unwrap();
        assert_eq!(spans(&p, 0), [(100, 200), (300, 400)]);
        assert_eq!(spans(&p, 1), [(0, 500)]);
    }

    #[test]
    fn duplicate_uses_the_end_of_the_editable_selection() {
        let (mut p, ids) = mixed_selection();
        let op = duplicate_op(&p, &ids).unwrap();
        ops::apply(&mut p, &op).unwrap();
        assert_eq!(spans(&p, 0), [(100, 200), (200, 300)]);
        assert_eq!(spans(&p, 1), [(0, 500)]);
    }

    #[test]
    fn split_at_markers_cuts_once_per_marker_inside_the_clip() {
        use crate::fx_inspector::tests::{commit, project};
        let mut p = project();
        for (n, ms) in [250, 500, 750, 0, 1500].into_iter().enumerate() {
            p.markers.push(Marker { id: format!("m{n}"), at: Time::from_millis(ms), name: "Beat".into() });
        }
        let split = commit(&p, &split_at_markers_op(&p, "a").unwrap());
        let ends: Vec<_> = split.tracks[0].items.iter().take(4).map(|item| item.end).collect();
        assert_eq!(ends, [250, 500, 750, 1000].map(Time::from_millis));
        assert_eq!(split.tracks[0].items.len(), p.tracks[0].items.len() + 3);
        assert!(split_at_markers_op(&p, "img").is_none(), "no marker inside");
        assert!(split_at_markers_op(&p, "locked").is_none());
    }

    #[test]
    fn paste_effects_replaces_the_look_but_keeps_what_belongs_to_the_clip() {
        use crate::fx_inspector::tests::{commit, fx, project};
        use serde_json::json;
        let patch = |id: &str, look: serde_json::Value| Op::Patch { item: id.into(), set: json!({"look": look}) };
        let glow = json!({"color": "#FFD27A", "radius": 20.0, "intensity": 0.8});
        let mut p = commit(&project(), &patch("a", json!({"opacity": 0.5, "blend": "screen", "transform": {"x": 90.0},
            "color": {"sliders": {"exposure": 0.5}}, "fx": {"glow": glow,
            "pin": {"clip": "b", "point": {"at": 0, "x": 0.5, "y": 0.5, "size": 0.1}}}})));
        p = commit(&p, &patch("b", json!({"fx": {"stroke": {"color": "#FFFFFF", "width": 4.0}}})));
        let (source, targets) = (p.tracks[0].items[0].clone(), ["b", "img", "locked"].map(String::from));
        let (op, clips) = paste_effects_op(&p, &source, &targets).unwrap();
        let pasted = commit(&p, &op);
        assert_eq!(clips, 2);
        for id in ["b", "img"] {
            assert_eq!(fx(&pasted, id), json!({"glow": glow}));
            let (t, i) = ops::find(&pasted, id).unwrap();
            let look = crate::panels::look_of(&pasted.tracks[t].items[i]).unwrap();
            assert_eq!((look.opacity, look.transform.x), (0.5, 0.));
            assert_eq!(look.blend, plastic_core::model::BlendMode::Screen);
            assert_eq!(look.color.sliders.as_ref().unwrap().exposure, 0.5);
        }
        assert_eq!(pasted.tracks[1], p.tracks[1]);
        assert!(paste_effects_op(&p, &source, &targets[2..]).is_none());
        let tracked = json!({"shape": {"type": "ellipse", "x": 0.5, "y": 0.5, "w": 0.4, "h": 0.4}, "feather": 0.0, "expand": 0.0, "invert": false,
            "track": {"at": 0, "x": 0.5, "y": 0.5, "size": 0.1}});
        p = commit(&p, &patch("a", json!({"fx": {"pin": null, "secondary": {"window": tracked, "grade": {"sliders": {"exposure": 0.5}}}}})));
        let (op, _) = paste_effects_op(&p, &p.tracks[0].items[0].clone(), &targets[..1]).unwrap();
        assert_eq!(fx(&commit(&p, &op), "b")["secondary"]["window"].get("track"), None, "tracking follows a point of the copied clip");
    }

    #[test]
    fn delete_skips_locked_clips_and_counts_them() {
        let (mut p, ids) = mixed_selection();
        let (op, kept) = delete_selection(&p, &ids).unwrap();
        ops::apply(&mut p, &op).unwrap();
        assert_eq!((spans(&p, 0), spans(&p, 1), kept), (vec![], vec![(0, 500)], 1));
        assert_eq!(delete_selection(&p, &ids[1..]), Err(ALL_LOCKED));
    }

    #[test]
    fn split_skips_locked_clips_and_says_why_nothing_split() {
        let (mut p, ids) = mixed_selection();
        let at = |second: i64| Time::from_millis(second * 1000);
        (p.tracks[0].items[0].start, p.tracks[0].items[0].end) = (at(1), at(3));
        p.tracks[1].items[0].end = at(5);
        assert_eq!(split_selection(&p, &ids, at(7)), Err("No selected clip is under the playhead."));
        assert_eq!(split_selection(&p, &ids, at(4)), Err(ALL_LOCKED));
        let op = split_selection(&p, &ids, at(2)).unwrap();
        ops::apply(&mut p, &op).unwrap();
        assert_eq!((spans(&p, 0), spans(&p, 1)),
            (vec![(at(1).0, at(2).0), (at(2).0, at(3).0)], vec![(0, at(5).0)]));
    }

    #[test]
    fn paste_and_duplicate_select_only_the_new_clips() {
        let (mut p, ids) = mixed_selection();
        p.tracks[1].locked = false;
        for op in [paste_op(&p, &copy_items(&p, &ids), Time(600)).unwrap(), duplicate_op(&p, &ids).unwrap()] {
            let mut after = p.clone();
            ops::apply(&mut after, &op).unwrap();
            let added = added_items(&p, &after, &op).expect("an insert batch selects its clips");
            assert_eq!(added.len(), 2);
            assert!(ids.iter().all(|id| !added.contains(id)));
        }
        let delete = Op::Batch { ops: vec![Op::Delete { item: "a".into() }] };
        assert_eq!(added_items(&p, &p, &delete), None);
    }

    #[test]
    fn cut_deletes_the_editable_item_but_keeps_the_locked_item() {
        let (mut p, ids) = mixed_selection();
        let clip = copy_items(&p, &ids);
        let op = cut_op(&p, &ids).unwrap();
        ops::apply(&mut p, &op).unwrap();
        assert!(spans(&p, 0).is_empty());
        assert_eq!(spans(&p, 1), [(0, 500)]);
        let op = paste_op(&p, &clip, Time(200)).unwrap();
        ops::apply(&mut p, &op).unwrap();
        assert_eq!(spans(&p, 0), [(300, 400)]);
        assert_eq!(spans(&p, 1), [(0, 500)]);
    }

    #[test]
    fn move_left_is_clamped_by_the_first_editable_item() {
        let (mut p, ids) = mixed_selection();
        let op = move_selection(&p, &ids, Time(-150)).unwrap();
        ops::apply(&mut p, &op).unwrap();
        assert_eq!(spans(&p, 0), [(0, 100)]);
        assert_eq!(spans(&p, 1), [(0, 500)]);
    }

    #[test]
    fn releasing_a_selection_without_movement_does_not_move_items() {
        let (p, ids) = mixed_selection();
        assert!(move_selection(&p, &ids, Time::ZERO).is_none());
    }

    #[test]
    fn move_refuses_a_start_that_overflows_instead_of_wrapping_to_zero() {
        let (mut p, ids) = mixed_selection();
        if let Some(op) = move_selection(&p, &ids[..1], Time(i64::MAX)) {
            ops::apply(&mut p, &op).unwrap();
        }
        assert_eq!(spans(&p, 0), [(100, 200)]);
    }

    #[test]
    fn move_with_representable_start_still_refuses_an_overflowing_end() {
        let (mut p, ids) = mixed_selection();
        let op = move_selection(&p, &ids[..1], Time(i64::MAX - 150)).unwrap();
        assert!(
            ops::apply(&mut p, &op)
                .unwrap_err()
                .to_string()
                .contains("moved item end")
        );
        assert_eq!(spans(&p, 0), [(100, 200)]);
    }

    #[test]
    fn paste_refuses_an_overflowing_end_even_when_the_start_fits() {
        let (p, ids) = mixed_selection();
        let clip = copy_items(&p, &ids[..1]);
        assert!(paste_op(&p, &clip, Time(i64::MAX - 50)).is_none());
        let mut near_limit = p;
        let op = paste_op(&near_limit, &clip, Time(i64::MAX - 100)).unwrap();
        ops::apply(&mut near_limit, &op).unwrap();
        assert_eq!(
            spans(&near_limit, 0),
            [(100, 200), (i64::MAX - 100, i64::MAX)]
        );
    }

    #[test]
    fn prompt_typing_replaces_selection_then_edits_and_submits() {
        let mut field = TextField::new("Video", false);
        let press = |field: &mut TextField, s: &str| {
            prompt_input(field, &key(s), || Some("pasted\nmore".into()))
        };
        assert_eq!(press(&mut field, "shift-t"), PromptKey::Edited);
        for k in ["a", "space", "x", "backspace", "cmd-s"] {
            press(&mut field, k);
        }
        assert_eq!(press(&mut field, "enter"), PromptKey::Submit);
        assert_eq!(field.text, "Ta ");
        press(&mut field, "cmd-a");
        press(&mut field, "cmd-v");
        assert_eq!(field.text, "pasted");
        press(&mut field, "cmd-a");
        press(&mut field, "backspace");
        assert_eq!(field.text, "");
        assert_eq!(press(&mut field, "escape"), PromptKey::Cancel);
    }

    #[test]
    fn modal_text_field_cut_copy_and_history_share_inline_semantics() {
        let mut field = TextField::new("modal", false);
        let press = |field: &mut TextField, s: &str| {
            prompt_input(field, &key(s), || Some("from paste".into()))
        };
        press(&mut field, "cmd-a");
        assert_eq!(press(&mut field, "cmd-c"), PromptKey::Copy("modal".into()));
        assert_eq!(press(&mut field, "cmd-x"), PromptKey::Copy("modal".into()));
        assert_eq!(field.text, "");
        assert_eq!(press(&mut field, "cmd-z"), PromptKey::Edited);
        assert_eq!(field.text, "modal");
        assert_eq!(press(&mut field, "cmd-shift-z"), PromptKey::Edited);
        assert_eq!(field.text, "");
        press(&mut field, "cmd-v");
        assert_eq!(field.text, "from paste");
    }

    #[test]
    fn guarded_prompt_rejects_a_stale_indexed_target() {
        let mut project: Project = serde_json::from_value(serde_json::json!({
            "id":"p","name":"Test","canvas":{"width":320,"height":180,"fps":30,"sample_rate":48000},"media":{},
            "tracks":[{"id":"t","name":"Captions","kind":"caption","visible":true,"muted":false,"items":[
                {"id":"c","name":"Caption","start":0,"end":"1s","type":"caption","text":"old","style":{"preset":"classic","position":"bottom","highlight":"#fff","segments":[]},"words":[{"text":"old","start":0,"end":"1s"}]}
            ]}]
        })).unwrap();
        let expected = "old".to_string();
        let prompt = Prompt {
            label: "Word text",
            field: TextField::new(&expected, false),
            item: "c".into(),
            edit: PromptEdit::Dialog { validate: Some(Box::new(move |project, id| {
                ops::find(project, id).is_some_and(|(t, i)| {
                    matches!(&project.tracks[t].items[i].content, plastic_core::model::Content::Caption { words, .. } if words.first().is_some_and(|w| w.text == expected))
                })
            })),
            make: Box::new(|text| DialogEdit::Word(0, text)) },
        };
        assert!(prompt_target_current(&prompt, &project));
        if let plastic_core::model::Content::Caption { words, .. } =
            &mut project.tracks[0].items[0].content
        {
            words[0].text = "external change".into();
        }
        assert!(!prompt_target_current(&prompt, &project));
    }
}

use super::*;
use crate::{browser::LibraryFilter, chrome::flex_row, icons::Icon, theme as t};
use plastic_core::layout::{Binding, Preset, Slot, Zoom};
use plastic_core::model::{Content, Gain, Item, MediaKind, Track, TrackKind};
use plastic_core::time::Time;
use std::collections::BTreeSet;

const SOURCE_TRACK: &str = "layout-source-";

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct SlotTarget {
    pub layout: String,
    pub index: usize,
}

impl SlotTarget {
    fn get<'a>(&self, project: &'a Project) -> Result<(&'a Item, &'a [Binding])> {
        let (row, column) = ops::find(project, &self.layout).context("The layout is no longer in the timeline")?;
        let track = &project.tracks[row];
        let item = &track.items[column];
        let Content::LayoutSwitch { preset, slots } = &item.content else {
            anyhow::bail!("Select a layout window");
        };
        anyhow::ensure!(!track.locked, "Unlock the Layout track first");
        anyhow::ensure!(preset.slot(self.index).is_some(), "This preset has no slot {}", self.index + 1);
        Ok((item, slots))
    }
}

pub(crate) fn slot_media(kind: &MediaKind) -> bool {
    matches!(kind, MediaKind::Image { .. } | MediaKind::Video { .. })
}

fn source_clip(track: &str) -> String {
    format!("{track}-media")
}

pub(crate) fn generated_source(track: &Track) -> bool {
    if !track.id.starts_with(SOURCE_TRACK) { return false; }
    let clip = source_clip(&track.id);
    track.items.iter().any(|item| item.id == clip)
}

pub(crate) fn fill_slot(project: &Project, target: &SlotTarget, id: &str) -> Result<Option<Op>> {
    let (layout, slots) = target.get(project)?;
    let media = project.media.get(id).context("This file is no longer in the library")?;
    let existing = slots.iter().find(|slot| slot.slot_index == target.index);
    if existing.and_then(|slot| project.tracks.iter().find(|track| track.id == slot.track_id))
        .is_some_and(|track| generated_source(track) && track.items.iter().any(|item| {
            item.id == source_clip(&track.id) && item.content.media() == Some(id)
        }))
    {
        return Ok(None);
    }
    let span = layout.end - layout.start;
    let (content, len) = match media.kind {
        MediaKind::Image { .. } => (Content::Image { media: id.into(), look: Default::default() }, span),
        MediaKind::Video { duration, has_audio, .. } => (Content::Video {
            media: id.into(), src_in: Time::ZERO, look: Default::default(), speed: Default::default(),
            audio_source: None, audio: has_audio.then_some(Gain::UNITY),
        }, span.min(duration)),
        _ => anyhow::bail!("Layout slots accept video or images"),
    };
    anyhow::ensure!(len >= Time::of_frame(1, project.canvas.fps), "The source is shorter than one frame");
    let track = (1..).map(|n| format!("{SOURCE_TRACK}{n}")).find(|id| {
        !project.tracks.iter().any(|track| &track.id == id) && ops::find(project, &source_clip(id)).is_none()
    }).expect("free layout source ID");
    let other_rows = slots.iter().filter(|slot| slot.slot_index != target.index)
        .filter_map(|slot| project.tracks.iter().position(|track| track.id == slot.track_id)
            .map(|row| (slot.slot_index, row))).collect::<Vec<_>>();
    // For picture-in-picture, a newly filled inset must draw above the main slot.
    let index = other_rows.iter().filter(|(slot, _)| *slot < target.index).map(|(_, row)| *row).min()
        .or_else(|| other_rows.iter().map(|(_, row)| row + 1).max())
        .or_else(|| project.tracks.iter().position(|track| track.kind == TrackKind::Video
            && track.items.iter().any(|item| matches!(item.content, Content::Video { .. } | Content::Image { .. }))))
        .unwrap_or(project.tracks.len());
    let item = Item {
        id: source_clip(&track), name: media.name.clone(),
        start: layout.start, end: layout.start + len, content,
        hidden: false, z_index: 0., unsupported: Default::default(),
    };
    let mut next = slots.to_vec();
    next.retain(|slot| slot.slot_index != target.index);
    next.push(Binding { slot_index: target.index, track_id: track.clone() });
    next.sort_unstable_by_key(|slot| slot.slot_index);
    Ok(Some(Op::Batch { ops: vec![
        Op::AddTrack { id: track.clone(), name: format!("Layout slot {} · {}", target.index + 1, media.name),
            kind: TrackKind::Video, index },
        Op::Insert { track, item: Box::new(item) },
        Op::Patch { item: target.layout.clone(), set: serde_json::json!({"slots": next}) },
    ] }))
}

fn touches_slots(project: &Project, op: &Op) -> bool {
    match op {
        Op::Patch { set, .. } => set.get("slots").is_some(),
        Op::Delete { item } => ops::find(project, item).is_some_and(|(row, column)| {
            matches!(project.tracks[row].items[column].content, Content::LayoutSwitch { .. })
        }),
        Op::Batch { ops } => ops.iter().any(|op| touches_slots(project, op)),
        _ => false,
    }
}

fn bound_tracks(project: &Project) -> BTreeSet<&str> {
    project.tracks.iter().filter(|track| track.kind == TrackKind::Layout)
        .flat_map(|track| &track.items).flat_map(|item| match &item.content {
            Content::LayoutSwitch { slots, .. } => slots.as_slice(),
            _ => &[],
        }).map(|binding| binding.track_id.as_str()).collect()
}

pub(crate) fn prune_replaced_slot_media(before: &Project, after: &mut Project, op: &Op) -> Result<()> {
    if !touches_slots(before, op) { return Ok(()); }
    let bound = bound_tracks(after);
    let unused = bound_tracks(before).difference(&bound).filter_map(|&id| {
        before.tracks.iter().find(|track| track.id == id && generated_source(track))
    }).map(|track| track.id.as_str()).collect::<BTreeSet<_>>();
    for track in after.tracks.iter_mut().filter(|track| unused.contains(track.id.as_str())) {
        anyhow::ensure!(!track.locked, "Unlock {} before clearing its layout slot", track.name);
        let clip = source_clip(&track.id);
        track.items.retain(|item| item.id != clip);
    }
    after.tracks.retain(|track| !unused.contains(track.id.as_str()) || !track.items.is_empty());
    Ok(())
}

#[derive(Clone, Copy)]
pub(crate) enum LayoutChoice {
    Arrangement(Preset),
    DynamicZoom,
}

impl LayoutChoice {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Arrangement(preset) => preset.label(),
            Self::DynamicZoom => "Dynamic Zoom",
        }
    }

    fn matches(self, item: &Item) -> bool {
        matches!((self, &item.content), (Self::Arrangement(_), Content::LayoutSwitch { .. })
            | (Self::DynamicZoom, Content::LayoutZoom { .. }))
    }

    pub(crate) fn edit(self, project: &Project, at: Time) -> Result<(Op, Time)> {
        let layout_tracks = || project.tracks.iter().filter(|track| track.kind == TrackKind::Layout && track.visible);
        let matching = || layout_tracks().flat_map(|track| track.items.iter().map(move |item| (track, item)))
            .filter(|(_, item)| !item.hidden && self.matches(item));
        if let Some((track, item)) = matching().find(|(_, item)| item.start <= at && at < item.end) {
            anyhow::ensure!(!track.locked, "Unlock the Layout track first");
            return Ok(match self {
                Self::Arrangement(preset) => (panels::layout_preset_edit(project, item.id.clone(), preset), at),
                Self::DynamicZoom => (Op::Patch { item: item.id.clone(), set: serde_json::json!({"zoom": Zoom::default()}) },
                    item.start + Time((item.end - item.start).0 / 2)),
            });
        }
        let (len, content) = match self {
            Self::Arrangement(preset) => (5000, Content::LayoutSwitch {
                preset, slots: panels::layout_preset_bindings(project, None, preset),
            }),
            Self::DynamicZoom => (2000, Content::LayoutZoom { zoom: Zoom::default() }),
        };
        let desired_end = Time(at.0.saturating_add(Time::from_millis(len).0));
        let until = matching().map(|(_, item)| item.start).filter(|&start| start > at)
            .min().map_or(desired_end, |start| start.min(desired_end));
        anyhow::ensure!(until - at >= Time::of_frame(1, project.canvas.fps),
            "There is no room before the next layout window");
        let mut ops = Vec::new();
        let track = if let Some(track) = layout_tracks().find(|track| !track.locked) {
            track.id.clone()
        } else {
            let id = std::iter::once("layout".into()).chain((2..).map(|n| format!("layout-{n}")))
                .find(|id| !project.tracks.iter().any(|track| track.id == *id)).expect("free Layout track ID");
            ops.push(Op::AddTrack { id: id.clone(), name: "Layout".into(), kind: TrackKind::Layout, index: 0 });
            id
        };
        let item = Item {
            id: String::new(), name: self.label().into(), start: at, end: until, content,
            hidden: false, z_index: 0., unsupported: Default::default(),
        };
        ops.push(Op::Insert { track, item: Box::new(item) });
        Ok((Op::Batch { ops }, at + Time((until - at).0 / 2)))
    }

    pub(crate) fn diagram(self) -> gpui::Div {
        match self {
            Self::Arrangement(preset) => div().size_full().relative().bg(rgb(0x263957))
                .children((0..).map_while(|index| preset.slot(index)).enumerate().map(|(index, Slot([x, y, w, h]))| {
                    div().absolute().left(gpui::relative(x as f32)).top(gpui::relative(y as f32))
                        .w(gpui::relative(w as f32)).h(gpui::relative(h as f32)).p(px(2.))
                        .child(div().size_full().rounded(px(3.)).bg(rgb(if index == 0 { 0x3e608f } else { 0x596fa3 }))
                            .flex().items_center().justify_center().text_color(rgb(t::WHITE))
                            .text_size(px(t::META)).child((index + 1).to_string()))
                })),
            Self::DynamicZoom => div().size_full().flex().items_center().justify_center().bg(rgb(0x533955))
                .child(div().w(gpui::relative(0.7)).h(gpui::relative(0.65)).rounded(px(t::XS))
                    .border_1().border_color(gpui::rgba(0xf7d5ff70)).flex().items_center().justify_center()
                    .child(Icon::Expand.draw(rgb(0xf7d5ff), 18.))),
        }
    }
}

impl Preview {
    pub(crate) fn fill_slot_button(&self, target: SlotTarget, cx: &Context<Self>) -> gpui::Stateful<gpui::Div> {
        let id = format!("layout_library_slot_{}", target.index);
        self.chrome.measured.editor_action(
            t::keyboard_button(crate::chrome::text_button(gpui::SharedString::from(id.clone()), "From library…")),
            id, cx, move |this, window, cx| {
                this.show_library_filter(LibraryFilter::LayoutMedia, true, window);
                this.f4_layout_slot = Some(target.clone());
                cx.notify();
            })
    }

    pub(crate) fn apply_library_slot(&mut self, target: &SlotTarget, media: &str, window: &mut Window) {
        match fill_slot(&self.project, target, media) {
            Ok(edit) => {
                if let Some(op) = edit {
                    self.edit_with_selection(op, true);
                    if self.note.is_some() { return; }
                }
                self.finish_slot_picker(window);
            }
            Err(error) => self.note = Some(format!("{error:#}")),
        }
    }

    pub(crate) fn finish_slot_picker(&mut self, window: &mut Window) {
        let width = f32::from(window.viewport_size().width);
        self.show_library_filter(LibraryFilter::Layouts, !crate::chrome::Chrome::compact(width), window);
        self.chrome.set_panel(crate::chrome::SidePanel::Inspector, width, true);
    }

    pub(crate) fn layout_library_controls(&self, item: &Item, preset: Preset, cx: &Context<Self>) -> gpui::Div {
        crate::panels::section("Fill from library")
            .children((0..).take_while(|&index| preset.slot(index).is_some()).map(|index| {
                flex_row().justify_between()
                    .child(format!("Slot {}", index + 1))
                    .child(self.fill_slot_button(SlotTarget { layout: item.id.clone(), index }, cx))
            }))
    }
}

#[cfg(test)]
#[path = "f4_layout_tests.rs"]
mod f4_layout_tests;

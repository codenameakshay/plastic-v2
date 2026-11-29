use super::*;
use crate::chrome::{flex_row, heading, text_button};
use crate::theme as t;
use plastic_core::layout::{Binding, Preset};
use plastic_core::model::{Content, Item, TrackKind};

pub(crate) fn bind_slot(project: &Project, item_id: &str, index: usize, track: Option<&str>) -> Option<Op> {
    let (row, item) = ops::find(project, item_id)?;
    let lane = &project.tracks[row];
    let Content::LayoutSwitch { preset, slots } = &lane.items[item].content else { return None };
    if lane.locked || preset.slot(index).is_none() {
        return None;
    }
    if let Some(track) = track
        && !project.tracks.iter().any(|candidate| candidate.id == track && candidate.kind == TrackKind::Video)
    {
        return None;
    }
    let mut next = slots.clone();
    next.retain(|slot| slot.slot_index != index && track != Some(slot.track_id.as_str()));
    if let Some(track_id) = track {
        next.push(Binding { slot_index: index, track_id: track_id.into() });
    }
    next.sort_unstable_by_key(|slot| slot.slot_index);
    (next != *slots).then(|| Op::Patch { item: item_id.into(), set: serde_json::json!({"slots": next}) })
}

impl Preview {
    pub(crate) fn layout_slot_pickers(&self, item: &Item, preset: Preset, slots: &[Binding],
        locked: bool, cx: &Context<Self>) -> impl IntoElement {
        let mut group = div().flex().flex_col().gap(px(t::SM));
        let tracks: Vec<_> = self.project.tracks.iter().filter(|track| track.kind == TrackKind::Video).collect();
        for index in (0..).take_while(|&index| preset.slot(index).is_some()) {
            let selected = slots.iter().find(|slot| slot.slot_index == index)
                .and_then(|slot| tracks.iter().find(|track| track.id == slot.track_id));
            let label = selected.map_or("None", |track| track.name.as_str());
            let mut section = div().flex().flex_col().gap(px(t::XS))
                .child(flex_row().justify_between().child(heading(format!("Slot {}", index + 1))).child(label.to_owned()));
            if !locked {
                let mut choices = div().flex().flex_wrap().gap(px(t::XS));
                let select = |track: Option<&plastic_core::model::Track>| {
                    let (label, key, track_id) = track.map_or_else(
                        || ("None".into(), format!("layout-slot:{index}:none"), None),
                        |track| (track.name.clone(), format!("layout-slot:{index}:{}", track.id), Some(track.id.clone())),
                    );
                    let item = item.id.clone();
                    self.chrome.measured.editor_action(
                        t::keyboard_button(text_button(gpui::SharedString::from(key.clone()), label)),
                        key, cx, move |this, _, cx| {
                            if crate::app::proof_build() && this.no_activate
                                && std::env::var("PLASTIC_W3_DISCONNECT_LAYOUT_SLOT").as_deref() == Ok("1") {
                                return;
                            }
                            if let Some(edit) = bind_slot(&this.project, &item, index, track_id.as_deref()) {
                                this.edit_with_selection(edit, true);
                            }
                            cx.notify();
                        },
                    )
                };
                choices = choices.child(select(None)).children(tracks.iter().map(|track| select(Some(track))));
                section = section.child(div().text_color(rgb(t::SECONDARY)).child("Use existing track")).child(choices);
            }
            group = group.child(section);
        }
        group
    }
}

#[cfg(test)]
#[path = "w3_menus_layout.rs"]
mod w3_menus_layout;

use super::*;
use crate::browser::LibraryFilter;
use crate::chrome::{SidePanel, flex_row};
use crate::theme as t;
use gpui::{AnyElement, FontWeight};
use plastic_core::model::{Content, Project, TrackKind};
use serde_json::{Value, json};

const SHORT_LABELS_BELOW: f32 = 1100.;
const COLOUR_TIMELINE_H: f32 = 180.;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Workspace {
    #[default]
    Edit,
    Colour,
    Audio,
    Deliver,
}

impl Workspace {
    const ALL: [Workspace; 4] = [Self::Edit, Self::Colour, Self::Audio, Self::Deliver];

    pub(crate) fn proof(&self) -> Value {
        json!(format!("{self:?}"))
    }

    fn label(self, short: bool) -> &'static str {
        match (self, short) {
            (Self::Edit, false) => "Edit",
            (Self::Colour, false) => "Colour",
            (Self::Audio, false) => "Audio",
            (Self::Deliver, false) => "Deliver",
            (Self::Edit, true) => "E",
            (Self::Colour, true) => "C",
            (Self::Audio, true) => "A",
            (Self::Deliver, true) => "D",
        }
    }
}

/// The panel state a workspace controls. `filter: None` leaves the library filter alone.
#[derive(Clone, Copy)]
pub(crate) struct Layout {
    library: bool,
    inspector: bool,
    chat: bool,
    tab: Option<panels::Panel>,
    filter: Option<LibraryFilter>,
    timeline: Option<f32>,
    scopes: bool,
}

/// Edit restores what it had and Deliver keeps the current panels, so neither has a preset.
fn preset(workspace: Workspace, viewport_h: f32) -> Option<Layout> {
    match workspace {
        Workspace::Edit | Workspace::Deliver => None,
        Workspace::Colour => Some(Layout {
            library: false, inspector: true, chat: false, tab: Some(panels::Panel::Colour),
            filter: None, timeline: Some(COLOUR_TIMELINE_H), scopes: true,
        }),
        Workspace::Audio => Some(Layout {
            library: true, inspector: true, chat: false, tab: None,
            filter: Some(LibraryFilter::Audio), timeline: Some(viewport_h * 55. / 100.), scopes: false,
        }),
    }
}

/// The first video track in timeline order is the top one.
pub(crate) fn top_video_at(project: &Project, at: plastic_core::time::Time) -> Option<&str> {
    project.tracks.iter().filter(|track| track.kind == TrackKind::Video)
        .flat_map(|track| &track.items)
        .find(|item| matches!(item.content, Content::Video { .. }) && item.start <= at && at < item.end)
        .map(|item| item.id.as_str())
}

impl Preview {
    fn workspace_layout(&self, width: f32) -> Layout {
        Layout {
            library: self.chrome.panel_open(SidePanel::Library, width),
            inspector: self.chrome.panel_open(SidePanel::Inspector, width),
            chat: self.chrome.panel_open(SidePanel::Chat, width),
            tab: self.panel,
            filter: Some(self.chrome.library_filter),
            timeline: self.chrome.timeline_height,
            scopes: self.viewer.scopes,
        }
    }

    fn apply_layout(&mut self, layout: Layout, window: &mut Window) {
        let width = f32::from(window.viewport_size().width);
        match layout.filter {
            Some(filter) => self.show_library_filter(filter, layout.library, window),
            None => self.chrome.set_panel(SidePanel::Library, width, layout.library),
        }
        self.chrome.set_panel(SidePanel::Inspector, width, layout.inspector);
        self.chrome.set_panel(SidePanel::Chat, width, layout.chat);
        self.panel = layout.tab;
        self.chrome.timeline_height = layout.timeline;
        self.viewer.scopes = layout.scopes;
    }

    pub(crate) fn set_workspace(&mut self, workspace: Workspace, window: &mut Window) {
        let size = window.viewport_size();
        let from = self.workspace_mode;
        if from == Workspace::Deliver && workspace != Workspace::Deliver
            && self.export_dialog && self.export.is_none()
        {
            self.close_export_dialog();
        }
        if from == Workspace::Edit && workspace != Workspace::Edit {
            self.chrome.edit_layout = Some(self.workspace_layout(f32::from(size.width)));
        }
        let layout = if workspace == Workspace::Edit {
            self.chrome.edit_layout.take()
        } else {
            preset(workspace, f32::from(size.height))
        };
        if let Some(layout) = layout {
            self.apply_layout(layout, window);
        }
        match workspace {
            Workspace::Colour if self.selected.is_none() => {
                if let Some(id) = top_video_at(&self.project, self.playhead()).map(str::to_owned) {
                    self.select_item(id, false, false);
                }
            }
            Workspace::Deliver if !self.export_dialog => self.toggle_export_dialog(),
            _ => {}
        }
        self.workspace_mode = workspace;
        window.focus(&self.focus);
    }

    pub(crate) fn workspace_switcher(&self, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let short = self.chrome.layout_width(width) < SHORT_LABELS_BELOW;
        div().flex().flex_none().items_center().h(t::ui(24.)).p(px(1.))
            .rounded(t::ui(t::SM)).bg(rgb(t::SUNKEN)).border_1().border_color(gpui::rgba(t::BORDER))
            .children(Workspace::ALL.map(|workspace| {
                let active = self.workspace_mode == workspace;
                let name = format!("{workspace:?}");
                let segment = flex_row().id(("workspace", workspace as usize)).h_full().px(t::ui(t::MD))
                    .rounded(t::ui(t::XS)).cursor_pointer().text_size(t::ui(t::UI))
                    .text_color(rgb(if active { t::TEXT } else { t::TERTIARY }))
                    .when(active, |segment| segment.bg(rgb(t::ACCENT)).font_weight(FontWeight::SEMIBOLD))
                    .when(!active, |segment| segment.hover(|s| s.text_color(rgb(t::TEXT))))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .tooltip(t::measured_tip(&format!("{name} workspace (⌥{})", workspace as usize + 1), &self.chrome.measured))
                    .child(workspace.label(short));
                self.chrome.measured.target(segment, format!("workspace_{}", name.to_lowercase()))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.set_workspace(workspace, window);
                        cx.notify();
                    }))
            }))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plastic_core::time::Time;

    #[test]
    fn presets_match_the_plan() {
        assert!(preset(Workspace::Edit, 900.).is_none() && preset(Workspace::Deliver, 900.).is_none());
        let colour = preset(Workspace::Colour, 900.).unwrap();
        assert!(!colour.library && colour.inspector && colour.scopes && colour.tab == Some(panels::Panel::Colour));
        assert_eq!(colour.timeline, Some(180.));
        let audio = preset(Workspace::Audio, 900.).unwrap();
        assert!(audio.library && !audio.scopes && audio.tab.is_none());
        assert!(audio.filter == Some(LibraryFilter::Audio));
        assert_eq!(audio.timeline, Some(495.));
    }

    #[test]
    fn labels_shrink_to_letters() {
        let long: Vec<_> = Workspace::ALL.map(|w| w.label(false)).to_vec();
        let short: Vec<_> = Workspace::ALL.map(|w| w.label(true)).to_vec();
        assert_eq!(long, ["Edit", "Colour", "Audio", "Deliver"]);
        assert_eq!(short, ["E", "C", "A", "D"]);
    }

    #[test]
    fn colour_picks_the_video_clip_under_the_playhead() {
        let project = crate::tests::project();
        assert_eq!(top_video_at(&project, Time::from_millis(500)), Some("clip"));
        assert_eq!(top_video_at(&project, Time::from_millis(2000)), None);
    }
}

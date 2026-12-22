use super::*;
use crate::icons::Icon;
use crate::theme as t;
use gpui::{AnyElement, Bounds, Div, FontWeight, Pixels, Point, ScrollHandle, Stateful, canvas};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

type ControlAction = Rc<dyn Fn(&mut Window, &mut gpui::App)>;

fn status_palette(status: Option<&str>) -> (u32, Option<u32>) {
    if status.is_some_and(|note| note.starts_with("Graphic source rejected:")) {
        (t::LINT_REFUSAL, Some(t::WARNING))
    } else if status.is_some_and(|note| note.contains("rejected") || note.contains("refused")) {
        (t::CONFLICT, Some(t::WARNING))
    } else {
        (t::DIALOG, None)
    }
}

#[test]
fn u4b_lint_notice_differs_from_conflict_at_readable_contrast() {
    fn luminance(color: u32) -> f64 {
        let channel = |shift| {
            let srgb = f64::from((color >> shift) & 0xff_u32) / 255.;
            if srgb <= 0.04045 { srgb / 12.92 } else { ((srgb + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
    }
    let contrast = |a, b| {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    };

    let (lint, accent) = status_palette(Some("Graphic source rejected: unsupported dynamic import"));
    let (conflict, _) = status_palette(Some("save refused: 2 conflicts need a choice"));
    let accent = accent.expect("lint refusal has an accent");
    assert_eq!(conflict, t::CONFLICT);
    assert_ne!(lint, conflict, "lint refusal and merge conflict share a background");
    assert_ne!(lint, status_palette(Some("Snapshot saved")).0);
    assert!(contrast(t::SECONDARY, lint) >= 4.5, "lint text contrast");
    assert!(contrast(t::TEXT, conflict) >= 4.5, "merge conflict text contrast");
    assert!(contrast(accent, lint) >= 3., "lint outline contrast");
}

#[derive(Clone, Default)]
pub struct Measured {
    bounds: Rc<RefCell<BTreeMap<String, Bounds<Pixels>>>>,
    actions: Rc<RefCell<BTreeMap<String, ControlAction>>>,
}

impl Measured {
    pub fn clear(&self) {
        self.bounds.borrow_mut().clear();
        self.actions.borrow_mut().clear();
    }

    pub fn mark(&self, name: impl Into<String>) -> impl IntoElement {
        self.mark_bounds(name, 0.)
    }

    pub fn mark_track_button(&self, name: impl Into<String>) -> impl IntoElement {
        // A keyboard button's one-point border is part of its hitbox.
        self.mark_bounds(name, 1.)
    }

    pub fn recovery_copy(&self, name: &'static str, text: impl Into<gpui::SharedString>) -> Div {
        let text = text.into();
        if !crate::app::proof_build() {
            return meta_text(text);
        }
        let styled = gpui::StyledText::new(text.clone());
        let layout = styled.layout().clone();
        let measurements = self.bounds.clone();
        div().relative().text_size(t::ui(t::META)).line_height(t::ui(t::META_LINE))
            .text_color(rgb(t::SECONDARY)).child(styled).child(
                canvas(move |bounds, window, _| {
                    let clip = window.content_mask().bounds.intersect(&bounds);
                    let fits = text.char_indices().map(|(index, _)| index).chain([text.len()])
                        .all(|index| layout.position_for_index(index).is_some_and(|mut caret| {
                            let first = clip.contains(&caret);
                            caret.y += layout.line_height() - px(1.);
                            first && clip.contains(&caret)
                        }));
                    if fits {
                        measurements.borrow_mut().insert(name.to_owned(), bounds);
                    }
                }, |_, (), _, _| {}).absolute().top_0().left_0().size_full(),
            )
    }

    fn mark_bounds(&self, name: impl Into<String>, border: f32) -> impl IntoElement {
        let name = name.into();
        let measurements = self.bounds.clone();
        let marker = canvas(
            move |bounds: Bounds<Pixels>, window, _| {
                let mask = window.content_mask().bounds;
                if mask.contains(&bounds.center()) {
                    measurements.borrow_mut().insert(name.clone(), bounds.intersect(&mask));
                }
            },
            |_, (), _, _| {},
        )
        .absolute();
        if border == 0. {
            marker.top_0().left_0().size_full()
        } else {
            marker.top(px(-border)).bottom(px(-border)).left(px(-border)).right(px(-border))
        }
    }

    pub fn points(&self, height: f32) -> BTreeMap<String, [f32; 2]> {
        self.bounds
            .borrow()
            .iter()
            .map(|(name, b)| (name.clone(), [f32::from(b.center().x), height - f32::from(b.center().y)]))
            .collect()
    }

    pub fn track_target_sizes(&self) -> BTreeMap<String, [f32; 2]> {
        self.bounds.borrow().iter().filter(|(name, _)| name.starts_with("track:"))
            .map(|(name, b)| (name.clone(), [f32::from(b.size.width), f32::from(b.size.height)])).collect()
    }

    pub fn target_sizes(&self, names: &[&str]) -> BTreeMap<String, [f32; 2]> {
        names.iter().filter_map(|name| self.bounds(name).map(|bounds| {
            ((*name).to_owned(), [f32::from(bounds.size.width), f32::from(bounds.size.height)])
        })).collect()
    }

    pub fn point(&self, name: &str) -> Option<Point<Pixels>> {
        self.bounds(name).map(|bounds| bounds.center())
    }

    pub fn x(&self, name: &str) -> Option<f32> {
        self.point(name).map(|p| f32::from(p.x))
    }

    pub fn bounds(&self, name: &str) -> Option<Bounds<Pixels>> {
        self.bounds.borrow().get(name).copied()
    }

    pub fn contains(&self, name: &str, point: &Point<Pixels>) -> bool {
        self.bounds.borrow().get(name).is_some_and(|b| b.contains(point))
    }

    pub fn target(&self, button: Stateful<Div>, name: impl Into<String>) -> Stateful<Div> {
        button.relative().child(self.mark(name))
    }

    pub fn action(
        &self, button: Stateful<Div>, name: impl Into<String>,
        action: impl Fn(&mut Window, &mut gpui::App) + 'static,
    ) -> Stateful<Div> {
        self.action_if(button, name, |_| true, action)
    }

    fn action_if(
        &self, button: Stateful<Div>, name: impl Into<String>,
        accept: impl Fn(&gpui::ClickEvent) -> bool + 'static,
        action: impl Fn(&mut Window, &mut gpui::App) + 'static,
    ) -> Stateful<Div> {
        let name = name.into();
        let action: ControlAction = Rc::new(action);
        if crate::app::proof_build() {
            self.actions.borrow_mut().insert(name.clone(), action.clone());
        }
        self.target(button, name).on_click(move |event, window, cx| {
            if accept(event) { action(window, cx); }
        })
    }

    pub fn editor_action(
        &self, button: Stateful<Div>, name: impl Into<String>, cx: &Context<Preview>,
        action: impl Fn(&mut Preview, &mut Window, &mut Context<Preview>) + 'static,
    ) -> Stateful<Div> {
        let activate = cx.listener(move |editor, _: &(), window, cx| action(editor, window, cx));
        self.action(button, name, move |window, cx| activate(&(), window, cx))
    }

    pub fn editor_single_click_action(
        &self, button: Stateful<Div>, name: impl Into<String>, cx: &Context<Preview>,
        action: impl Fn(&mut Preview, &mut Window, &mut Context<Preview>) + 'static,
    ) -> Stateful<Div> {
        let activate = cx.listener(move |editor, _: &(), window, cx| action(editor, window, cx));
        self.action_if(button, name,
            |event| !matches!(event, gpui::ClickEvent::Mouse(event) if event.down.click_count > 1),
            move |window, cx| activate(&(), window, cx))
    }

    pub fn editor_hold_action(
        &self, button: Stateful<Div>, press: &'static str, release: &'static str,
        focus: gpui::FocusHandle, cx: &Context<Preview>, action: fn(&mut Preview, bool),
    ) -> Stateful<Div> {
        let handle = |held| {
            let update = cx.listener(move |editor, _: &(), _, cx| {
                action(editor, held);
                cx.notify();
            });
            Rc::new(move |window: &mut Window, cx: &mut gpui::App| update(&(), window, cx)) as ControlAction
        };
        let start = handle(true);
        let end = handle(false);
        if crate::app::proof_build() {
            let mut actions = self.actions.borrow_mut();
            actions.insert(press.to_owned(), start.clone());
            actions.insert(release.to_owned(), end.clone());
        }
        let press_mouse = start.clone();
        let press_key = start;
        let release_inside = end.clone();
        let release_key = end.clone();
        self.target(button.track_focus(&focus), press).child(self.mark(release))
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                window.focus(&focus);
                press_mouse(window, cx);
            })
            .on_mouse_up(MouseButton::Left, move |_, window, cx| release_inside(window, cx))
            .on_mouse_up_out(MouseButton::Left, move |_, window, cx| end(window, cx))
            .on_key_down(move |event, window, cx| {
                if matches!(event.keystroke.key.as_str(), "space" | "enter") {
                    cx.stop_propagation();
                    if !event.is_held { press_key(window, cx); }
                }
            })
            .on_key_up(move |event, window, cx| {
                if matches!(event.keystroke.key.as_str(), "space" | "enter") {
                    cx.stop_propagation();
                    release_key(window, cx);
                }
            })
    }

    pub fn visible_action(&self, name: &str) -> Option<ControlAction> {
        self.bounds(name)?;
        self.actions.borrow().get(name).cloned()
    }

    pub(crate) fn clear_actions(&self) {
        self.actions.borrow_mut().clear();
    }
}

pub struct Chrome {
    pub fonts: t::Fonts,
    pub measured: Measured,
    pub(crate) editor_zoom: crate::editor_zoom::EditorZoom,
    panels: Panels,
    panel_widths: PanelWidths,
    resize_panel: Option<(SidePanel, f32, f32)>,
    pub saved_at: Option<Instant>,
    pub timeline: bool,
    pub snap: bool,
    pub(crate) snap_edge: Option<f32>,
    pub timeline_height: Option<f32>,
    pub resize_timeline: Option<(f32, f32)>,
    pub drag_zoom: Option<(f32, f32)>,
    pub fit_previous: Option<View>,
    pub seek_reveal_pending: bool,
    pub timeline_art: crate::timeline_art::TimelineArt,
    pub split_mode: bool,
    pub(crate) edit_layout: Option<crate::pro_workspace::Layout>,
    pub split_hover: Option<(usize, String, plastic_core::time::Time)>,
    pub track_scroll: f32,
    pub empty_tracks_open: bool,
    pub clip_menu: Option<(String, Point<Pixels>)>,
    pub(crate) marker_menu: Option<(String, Point<Pixels>)>,
    /// The id of the open Inspector list.
    pub(crate) open_choice: Option<String>,
    pub(crate) selected_gap: Option<crate::w2_timeline_wiring::GapSelection>,
    pub(crate) gap_menu: Option<Point<Pixels>>,
    pub(crate) track_menu: Option<(String, Point<Pixels>)>,
    pub(crate) delete_track_pending: Option<plastic_core::model::Track>,
    pub(crate) expanded_keyframes: std::collections::HashSet<String>,
    pub(crate) replacement: Option<crate::w2_replace_clip::Replacement>,
    pub(crate) silence_job: Option<crate::w2_remove_silences::SilenceJob>,
    pub(crate) media_save: Option<(crate::w2_media_save::MediaSave, PathBuf)>,
    pub(crate) audio_job: Option<crate::w2_audio_menu::AudioJob>,
    pub(crate) library_selected: std::collections::BTreeSet<String>,
    pub(crate) library_menu: Option<String>,
    pub(crate) library_more: bool,
    pub(crate) library_list: bool,
    pub(crate) library_card_focus: std::collections::BTreeMap<String, gpui::FocusHandle>,
    pub(crate) media_delete: Option<crate::w2_library_cards::DeleteMedia>,
    pub(crate) ingest: Vec<crate::w2_media_ingest::IngestCard>,
    pub(crate) ingest_errors: Vec<(String, String)>,
    pub(crate) converted_media: std::collections::HashSet<PathBuf>,
    pub(crate) storage: crate::w2_library_storage::StoragePanel,
    pub(crate) insights: crate::w2_library_insights::Insights,
    pub(crate) reference: crate::w2_reference_link::ReferenceLink,
    pub(crate) recovery: Option<crate::w2_project_recovery::DraftRecovery>,
    pub(crate) recovery_discard_pending: bool,
    pub(crate) binding_capture: Option<&'static str>,
    pub(crate) binding_error: Option<String>,
    pub(crate) open_missing: Option<std::collections::BTreeSet<String>>,
    pub(crate) fade_menu: Option<(String, bool)>,
    pub(crate) proof_inspector_scroll: RefCell<Option<(usize, ScrollHandle)>>,
    pub(crate) grade_menu: Option<String>,
    pub help: bool,
    pub(crate) help_query: editing::TextField,
    pub(crate) help_selected: usize,
    pub(crate) help_scroll: gpui::ScrollHandle,
    pub(crate) project_page: Option<crate::project_menus::ProjectMenu>,
    pub(crate) menu_picker_open: bool,
    pub(crate) proof_menu: Option<(crate::project_menus::ProjectMenu, Vec<PathBuf>, Option<String>)>,
    pub library_filter: crate::browser::LibraryFilter,
    pub library_scroll: ScrollHandle,
    pub search: editing::TextField,
    pub search_active: bool,
    pub clock: ((u64, u32), gpui::SharedString),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SidePanel {
    Library,
    Inspector,
    Chat,
}

const COMPACT_WIDTH: f32 = 2. * (t::RAIL_W + t::LIBRARY_W + t::INSPECTOR_W + 2. * t::VIEWER_INSET);
const PANEL_DIVIDER_W: f32 = 8.;
const LIBRARY_WIDTH_RANGE: (f32, f32) = (184., 384.);
const INSPECTOR_WIDTH_RANGE: (f32, f32) = (208., 416.);

#[derive(Clone, Copy)]
struct PanelWidths {
    library: f32,
    inspector: f32,
    chat: f32,
}

impl Default for PanelWidths {
    fn default() -> Self {
        Self { library: t::LIBRARY_W, inspector: t::INSPECTOR_W, chat: t::INSPECTOR_W }
    }
}

impl PanelWidths {
    fn load() -> Self {
        let Ok(directory) = panel_widths_path() else { return Self::default() };
        Self {
            library: read_panel_width(&directory.join("library.json"), "width", t::LIBRARY_W, LIBRARY_WIDTH_RANGE),
            inspector: read_panel_width(&directory.join("inspector.json"), "width", t::INSPECTOR_W, INSPECTOR_WIDTH_RANGE),
            chat: read_panel_width(&directory.join("chat.json"), "width", t::INSPECTOR_W, INSPECTOR_WIDTH_RANGE),
        }
    }

    fn get(self, panel: SidePanel) -> f32 {
        match panel {
            SidePanel::Library => self.library,
            SidePanel::Inspector => self.inspector,
            SidePanel::Chat => self.chat,
        }
    }

    fn set(&mut self, panel: SidePanel, value: f32) {
        match panel {
            SidePanel::Library => self.library = value.clamp(LIBRARY_WIDTH_RANGE.0, LIBRARY_WIDTH_RANGE.1),
            SidePanel::Inspector => self.inspector = value.clamp(INSPECTOR_WIDTH_RANGE.0, INSPECTOR_WIDTH_RANGE.1),
            SidePanel::Chat => self.chat = value.clamp(INSPECTOR_WIDTH_RANGE.0, INSPECTOR_WIDTH_RANGE.1),
        }
    }

    fn store(self, panel: SidePanel) -> anyhow::Result<()> {
        let directory = panel_widths_path()?;
        let (name, width) = match panel {
            SidePanel::Library => ("library", self.library),
            SidePanel::Inspector => ("inspector", self.inspector),
            SidePanel::Chat => ("chat", self.chat),
        };
        crate::app::atomic_json(&directory.join(format!("{name}.json")), &serde_json::json!({ "width": width }))
    }
}

fn panel_widths_path() -> anyhow::Result<std::path::PathBuf> {
    use anyhow::Context;
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from)
        .filter(|path| path.is_absolute()).context("Set HOME to store panel widths")?;
    Ok(panel_widths_path_at(&home))
}

fn panel_widths_path_at(home: &std::path::Path) -> std::path::PathBuf {
    home.join("Library/Application Support/plastic/panel-widths")
}

fn read_panel_width(path: &std::path::Path, key: &str, default: f32, (min, max): (f32, f32)) -> f32 {
    let Ok(bytes) = std::fs::read(path) else { return default };
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes) else { return default };
    value.get(key).and_then(serde_json::Value::as_f64).map(|n| n as f32)
        .filter(|n| n.is_finite()).map(|n| n.clamp(min, max)).unwrap_or(default)
}

struct Panels {
    library: bool,
    inspector: bool,
    chat: bool,
    compact: Option<SidePanel>,
}

impl Default for Panels {
    fn default() -> Self {
        Self { library: true, inspector: true, chat: false, compact: None }
    }
}

impl Panels {
    fn workspace_sides(&self, width: f32) -> (bool, Option<SidePanel>) {
        let right = [SidePanel::Inspector, SidePanel::Chat].into_iter()
            .find(|&panel| self.open(panel, width));
        (self.open(SidePanel::Library, width), right)
    }

    fn open(&self, panel: SidePanel, width: f32) -> bool {
        if width < COMPACT_WIDTH {
            return self.compact == Some(panel);
        }
        match panel {
            SidePanel::Library => self.library,
            SidePanel::Inspector => self.inspector && !self.chat,
            SidePanel::Chat => self.chat,
        }
    }

    fn set(&mut self, panel: SidePanel, width: f32, open: bool) {
        if width < COMPACT_WIDTH {
            if open || self.compact == Some(panel) {
                self.compact = open.then_some(panel);
            }
            return;
        }
        match panel {
            SidePanel::Library => self.library = open,
            SidePanel::Inspector => {
                if open {
                    self.chat = false;
                }
                self.inspector = open;
            }
            SidePanel::Chat => self.chat = open,
        }
    }
}

impl Chrome {
    /// Highlights a command and brings its row into view. Three elements precede the rows
    /// (the bounds mark, heading, and search box); resetting at 0 avoids scrolling against the
    /// full-height bounds mark when the palette grows after filtering.
    pub(crate) fn select_command(&mut self, index: usize) {
        self.help_selected = index;
        if index == 0 {
            self.help_scroll = gpui::ScrollHandle::new();
        } else {
            self.help_scroll.scroll_to_item(index + 3);
        }
    }

    pub fn new(fonts: t::Fonts) -> Self {
        Self {
            fonts,
            measured: Measured::default(),
            editor_zoom: crate::editor_zoom::load(),
            panels: Panels::default(),
            panel_widths: PanelWidths::load(),
            resize_panel: None,
            saved_at: None,
            timeline: true,
            snap: true,
            snap_edge: None,
            timeline_height: None,
            resize_timeline: None,
            drag_zoom: None,
            fit_previous: None,
            seek_reveal_pending: false,
            timeline_art: Default::default(),
            split_mode: false,
            edit_layout: None,
            split_hover: None,
            track_scroll: 0.,
            empty_tracks_open: false,
            clip_menu: None,
            marker_menu: None,
            open_choice: None,
            selected_gap: None,
            gap_menu: None,
            track_menu: None,
            delete_track_pending: None,
            expanded_keyframes: Default::default(),
            replacement: None,
            silence_job: None,
            media_save: None,
            audio_job: None,
            library_selected: Default::default(),
            library_menu: None,
            library_more: false,
            library_list: true,
            library_card_focus: Default::default(),
            media_delete: None,
            ingest: Vec::new(),
            ingest_errors: Vec::new(),
            converted_media: Default::default(),
            storage: Default::default(),
            insights: Default::default(),
            reference: Default::default(),
            recovery: None,
            recovery_discard_pending: false,
            binding_capture: None,
            binding_error: None,
            open_missing: None,
            fade_menu: None,
            proof_inspector_scroll: RefCell::new(None),
            grade_menu: None,
            help: false,
            help_query: editing::TextField::new("", false),
            help_selected: 0,
            help_scroll: gpui::ScrollHandle::new(),
            project_page: None,
            menu_picker_open: false,
            proof_menu: None,
            library_filter: Default::default(),
            library_scroll: ScrollHandle::new(),
            search: editing::TextField::new("", false),
            search_active: false,
            clock: Default::default(),
        }
    }

    pub fn panel_open(&self, panel: SidePanel, width: f32) -> bool {
        self.panels.open(panel, self.layout_width(width))
    }

    pub fn active_drawer(&self, width: f32) -> Option<SidePanel> {
        self.active_drawer_at_layout_width(self.layout_width(width))
    }

    fn active_drawer_at_layout_width(&self, width: f32) -> Option<SidePanel> {
        Self::compact(width).then_some(self.panels.compact).flatten()
    }

    pub fn dismiss_drawer(&mut self, width: f32) {
        if let Some(panel) = self.active_drawer(width) {
            self.set_panel(panel, width, false);
        }
    }

    pub fn set_panel(&mut self, panel: SidePanel, width: f32, open: bool) {
        self.panels.set(panel, self.layout_width(width), open);
        self.search_active = false;
    }

    fn panel_width(&self, panel: SidePanel) -> f32 {
        self.panel_widths.get(panel)
    }

    fn set_panel_width(&mut self, panel: SidePanel, width: f32) {
        self.panel_widths.set(panel, width);
    }

    /// Interpret viewport points in the scaled UI's unzoomed layout space.
    pub fn layout_width(&self, width: f32) -> f32 {
        width / self.editor_zoom.scale()
    }

    pub fn compact_for_zoom(&self, width: f32) -> bool {
        Self::compact(self.layout_width(width))
    }

    pub fn zoomed_ui_width(&self, base_width: f32) -> f32 {
        base_width * self.editor_zoom.scale()
    }

    pub(crate) fn title_bar_height(&self) -> f32 {
        self.zoomed_ui_width(t::TITLE_H).max(28.)
    }

    pub fn compact(width: f32) -> bool {
        width < COMPACT_WIDTH
    }

    fn search_receives_keys(&mut self, width: f32) -> bool {
        self.search_active &= self.panel_open(SidePanel::Library, width);
        self.search_active
    }
}

pub fn heading(label: impl Into<gpui::SharedString>) -> Div {
    div()
        .text_size(t::ui(t::PANEL_TITLE))
        .line_height(t::ui(t::BODY_LINE))
        .font_weight(FontWeight::SEMIBOLD)
        .child(label.into())
}

pub fn section_heading(label: impl Into<gpui::SharedString>) -> Div {
    heading(label).text_size(t::ui(t::UI)).line_height(t::ui(t::META_LINE))
}

pub fn page_heading(label: impl Into<gpui::SharedString>) -> Div {
    heading(label).text_size(t::ui(t::PAGE_TITLE)).line_height(t::ui(t::PAGE_TITLE_LINE))
}

pub fn body_text(label: impl Into<gpui::SharedString>) -> Div {
    div().text_size(t::ui(t::BODY)).line_height(t::ui(t::BODY_LINE)).child(label.into())
}

pub fn meta_text(label: impl Into<gpui::SharedString>) -> Div {
    div().text_size(t::ui(t::META)).line_height(t::ui(t::META_LINE))
        .text_color(rgb(t::SECONDARY)).child(label.into())
}

pub fn number(font: &gpui::SharedString, width: f32, label: impl Into<gpui::SharedString>) -> Div {
    meta_text(label).font_family(font.clone()).w(t::ui(width)).flex_none().text_right()
}

pub fn utility_window(font: &gpui::SharedString) -> Div {
    div().relative().size_full().bg(rgb(t::PAGE)).text_color(rgb(t::TEXT))
        .font_family(font.clone()).text_size(t::ui(t::BODY)).line_height(t::ui(t::BODY_LINE))
        .flex().flex_col().items_center().pt(t::ui(t::TITLE_H))
}

pub fn utility_content() -> Div {
    div().w_full().max_w(t::ui(t::PAGE_MAX + t::PAGE_PAD * 2.))
        .px(t::ui(t::PAGE_PAD)).pt(t::ui(t::PAGE_PAD)).pb(t::ui(t::PAGE_PAD))
        .flex().flex_col().gap(t::ui(t::XL)).flex_1().min_h(t::ui(0.))
}

pub fn panel_card() -> Div {
    div().relative().flex().flex_col().min_w(t::ui(0.)).gap(t::ui(t::MD))
        .rounded(t::ui(t::PANEL_RADIUS)).p(t::ui(t::XL))
        .bg(rgb(t::SURFACE)).border_1().border_color(gpui::rgba(t::BORDER_STRONG))
}

pub fn panel_state(icon: Icon, error: bool, title: impl Into<gpui::SharedString>,
    explanation: impl Into<gpui::SharedString>) -> Div
{
    panel_state_content(icon, error, title, meta_text(explanation).max_w(t::ui(t::PROSE_MAX)))
}

pub fn panel_state_content(icon: Icon, error: bool, title: impl Into<gpui::SharedString>,
    explanation: impl IntoElement) -> Div
{
    let (ink, tint) = if error { (t::ERROR, t::ERROR_TINT) } else { (t::INTERACTION, t::INTERACTION_TINT) };
    div().flex().flex_col().gap(t::ui(t::MD)).min_w(t::ui(0.))
        .when(error, |state| state.p(t::ui(t::MD)).rounded(t::ui(t::CONTROL_RADIUS))
            .bg(rgb(t::SUNKEN)).border_1().border_color(rgb(t::ERROR_EDGE)))
        .child(div().size(t::ui(t::STATE_DISC)).flex_none().rounded_full()
            .flex().items_center().justify_center().bg(rgb(tint))
            .child(icon.draw(rgb(ink), t::STATE_ICON)))
        .child(div().flex().flex_col().gap(t::ui(t::XS))
            .child(heading(title)).child(explanation))
}

pub fn skeleton_rows() -> Div {
    div().flex().flex_col().gap(t::ui(t::SM)).pl(t::ui(t::LG))
        .children([0.86, 0.62, 0.73].map(|ratio| div().w(gpui::relative(ratio))
            .h(t::ui(t::MD)).rounded_full().bg(rgb(t::ELEVATED))))
}

pub fn flex_row() -> Div {
    div().flex().items_center().gap(t::ui(t::SM))
}

pub fn text_button(
    id: impl Into<gpui::ElementId>,
    label: impl Into<gpui::SharedString>,
) -> Stateful<Div> {
    flex_row()
        .id(id)
        .flex_none()
        .h(t::ui(26.))
        .px(t::ui(t::MD))
        .rounded(t::ui(t::CONTROL_RADIUS))
        .bg(rgb(t::RAISED))
        .text_color(rgb(t::TEXT))
        .hover(|s| s.bg(rgb(t::ELEVATED)))
        .active(|s| s.bg(rgb(t::ACCENT)))
        .cursor_pointer()
        .text_size(t::ui(t::UI))
        .child(label.into())
}

pub fn primary_button(id: impl Into<gpui::ElementId>, label: impl Into<gpui::SharedString>) -> Stateful<Div> {
    text_button(id, label).bg(rgb(t::PRIMARY_BUTTON)).text_color(rgb(t::PRIMARY_INK))
        .font_weight(FontWeight::SEMIBOLD).hover(|s| s.bg(rgb(t::PRIMARY_HOVER)))
        .active(|s| s.bg(rgb(t::PRIMARY_BUTTON)))
}

pub fn ghost_button(id: impl Into<gpui::ElementId>, label: impl Into<gpui::SharedString>) -> Stateful<Div> {
    text_button(id, label).bg(gpui::rgba(t::CLEAR)).text_color(rgb(t::SECONDARY))
}

fn dock_button(button: Stateful<Div>, open: bool) -> Stateful<Div> {
    t::keyboard_button(button).h(t::ui(t::CONTROL_TARGET))
        .when(open, |button| button.bg(rgb(t::ACCENT)).border_color(rgb(t::FIELD_EDGE)))
}

pub fn recovery_button(id: impl Into<gpui::ElementId>, label: impl Into<gpui::SharedString>) -> Stateful<Div> {
    text_button(id, label).bg(rgb(t::ACCENT)).font_weight(FontWeight::SEMIBOLD)
        .hover(|s| s.bg(rgb(t::ELEVATED)))
}

pub fn disabled_button(id: impl Into<gpui::ElementId>, label: impl Into<gpui::SharedString>) -> Stateful<Div> {
    flex_row().id(id).px(t::ui(t::MD)).h(t::ui(26.)).flex_none()
        .text_size(t::ui(t::UI)).text_color(rgb(t::DISABLED)).child(label.into())
}

pub fn menu_surface(id: impl Into<gpui::ElementId>) -> Stateful<Div> {
    div().id(id).occlude().w(t::ui(t::MENU_W)).flex().flex_col().p(t::ui(t::XS))
        .rounded(t::ui(t::PANEL_RADIUS)).border_1().border_color(gpui::rgba(t::BORDER_STRONG))
        .bg(rgb(t::DIALOG)).shadow_lg()
}

pub fn menu_row(id: impl Into<gpui::ElementId>, icon: Icon, label: &str, shortcut: &str, destructive: bool) -> Stateful<Div> {
    let ink = if destructive { t::ERROR } else { t::TEXT };
    t::keyboard_button(ghost_button(id, "").w_full().h(t::ui(t::MENU_ROW)).rounded(t::ui(t::SM))
        .gap(t::ui(t::MD)).text_color(rgb(ink))
        .child(icon.draw(rgb(ink), 14.))
        .child(div().flex_1().min_w(px(0.)).truncate().child(label.to_owned()))
        .child(div().flex_none().min_w(t::ui(18.)).text_right().text_size(t::ui(t::META))
            .text_color(rgb(t::SECONDARY)).child(shortcut.to_owned())))
}

pub fn menu_separator() -> Div {
    div().my(t::ui(t::XS)).h(t::ui(1.)).w_full().bg(gpui::rgba(t::BORDER))
}

pub fn timecode_millis(millis: u64) -> String {
    let s = millis / 1000;
    format!("{:02}:{:02}:{:02}.{:03}", s / 3600, s / 60 % 60, s % 60, millis % 1000)
}

pub fn timecode_secs(seconds: f64) -> String {
    timecode_millis((seconds * 1000.).round() as u64)
}

pub fn short_time(seconds: f64) -> String {
    let s = seconds.max(0.) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

fn ratio(mut a: u32, mut b: u32) -> u32 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a.max(1)
}

impl Preview {
    pub fn search_key(&mut self, key: &gpui::Keystroke, width: f32, cx: &mut Context<Self>) -> bool {
        if !self.chrome.search_receives_keys(width) {
            return false;
        }
        let command = &key.modifiers;
        if command.platform && !matches!(key.key.as_str(), "a" | "c" | "v" | "x" | "z" | "left" | "right")
        {
            self.chrome.search_active = false;
            return false;
        }
        let paste = crate::text_commands::paste(cx);
        match self.chrome.search.key(key, || paste) {
            editing::FieldKey::Commit => self.chrome.search_active = false,
            editing::FieldKey::Cancel => {
                self.chrome.search_active = false;
                self.chrome.search = editing::TextField::new("", false);
            }
            editing::FieldKey::Copy(text) => {
                crate::text_commands::copy(cx, text)
            }
            _ => {}
        }
        true
    }

    pub fn title_bar(&self, width: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let canvas = self.project.canvas;
        let gcd = ratio(canvas.width, canvas.height);
        let chip = format!(
            "{}:{} · {}fps",
            canvas.width / gcd,
            canvas.height / gcd,
            self.fps
        );
        let status = if self.dirty {
            Some("Unsaved changes")
        } else if self.chrome.saved_at.is_some_and(|at| at.elapsed() < Duration::from_secs(3)) {
            Some("✓ Saved")
        } else {
            None
        };
        let inspector_open = self.chrome.panel_open(SidePanel::Inspector, width);
        let chat_open = self.chrome.panel_open(SidePanel::Chat, width);
        let library_open = self.chrome.panel_open(SidePanel::Library, width);
        let export_percent = self.export.as_ref().map(|job| job.snapshot().percent);
        let bindings = cx.global::<crate::x2_bindings::Bindings>();
        let palette_tip = if bindings.command_palette_uses_cmd_k() {
            "Commands (⌘K or ⌘/)"
        } else {
            "Commands (⌘/ or ?)"
        };
        let export_tip = bindings.tip("Export video", crate::x2_bindings::Command::Export);
        let export_badge = bindings.is_bound(crate::x2_bindings::Command::Export)
            .then(|| bindings.label(crate::x2_bindings::Command::Export));
        let library_tip = bindings.tip(
            if library_open { "Hide Library" } else { "Show Library" },
            crate::x2_bindings::Command::ToggleLibrary,
        );
        flex_row()
            .h(px(self.chrome.title_bar_height()))
            .flex_none()
            .bg(rgb(t::RAIL))
            .border_b_1()
            .border_color(gpui::rgba(t::BORDER))
            .pl(px(84.))
            .pr(t::ui(t::MD))
            .gap(t::ui(t::MD))
            .child(
                flex_row()
                    .max_w(t::ui(280.))
                    .min_w(t::ui(0.))
                    .h(t::ui(27.))
                    .px(t::ui(t::MD))
                    .rounded(t::ui(t::SM))
                    .bg(rgb(t::RAISED))
                    .border_1()
                    .border_color(gpui::rgba(t::BORDER))
                    .child(Icon::Video.draw(rgb(t::TERTIARY), 13.))
                    .child(div().min_w(px(0.)).truncate().child(self.name.clone()))
                    .when(self.dirty, |tab| {
                        tab.child(div().flex_none().text_color(rgb(t::TERTIARY)).child("●"))
                    })
                    .when_some(export_percent, |tab, percent| {
                        tab.child(div().flex_none().text_size(t::ui(t::META)).child("Exporting"))
                            .child(div().relative().flex_none().w(t::ui(46.)).h(t::ui(5.))
                                .rounded(t::ui(2.)).bg(rgb(t::ACCENT))
                                .child(self.chrome.measured.mark("tab_export_progress"))
                                .child(div().w(t::ui(46. * f32::from(percent) / 100.)).h_full()
                                    .rounded(t::ui(2.)).bg(rgb(t::SELECTION))))
                    }),
            )
            .when_some(status, |bar, status| bar.child(
                div().flex_none().text_color(rgb(t::TERTIARY)).text_size(t::ui(t::META)).child(status)))
            .child(
                flex_row()
                    .id("title-drag")
                    .flex_1()
                    .min_w(t::ui(0.))
                    .h_full()
                    .px(t::ui(t::MD))
                    .text_color(rgb(t::TERTIARY))
                    .text_size(t::ui(t::META))
                    .on_mouse_down(MouseButton::Left, |ev, window, _| {
                        if ev.click_count == 2 {
                            window.zoom_window();
                        } else {
                            window.start_window_move();
                        }
                    })
                    .justify_center()
                    .child(self.workspace_switcher(width, cx)),
            )
            .child(
                div()
                    .flex_none()
                    .text_color(rgb(t::TERTIARY))
                    .font_family(self.chrome.fonts.mono.clone())
                    .text_size(t::ui(t::META))
                    .child(chip),
            )
            .child(
                self.chrome.measured.target(t::keyboard_button(t::icon_control(
                    "shortcut-help", Icon::Help, self.chrome.help,
                )).tooltip(t::measured_tip(palette_tip, &self.chrome.measured)), "shortcut_help")
                .on_click(cx.listener(|this, _, window, cx| {
                    this.toggle_command_palette(window);
                    cx.notify();
                })),
            )
            .child(
                self.chrome.measured.target(t::keyboard_button(flex_row()
                    .id("export")
                    .flex_none()
                    .h(t::ui(26.))
                    .px(t::ui(t::MD))
                    .rounded(t::ui(t::SM))
                    .cursor_pointer()
                    .text_size(t::ui(t::UI))
                    .font_weight(FontWeight::SEMIBOLD)
                    .when(self.export_sheet_visible() || self.total == 0, |button| button.bg(rgb(t::ELEVATED)).text_color(rgb(t::TEXT)))
                    .when(!self.export_sheet_visible() && self.total > 0, |button| button.bg(rgb(t::PRIMARY_BUTTON))
                        .text_color(rgb(t::PRIMARY_INK)).hover(|s| s.bg(rgb(t::PRIMARY_HOVER)))
                        .active(|s| s.bg(rgb(t::PRIMARY_BUTTON))))
                    .tooltip(t::measured_tip(&export_tip, &self.chrome.measured))
                    .child(if self.export.is_some() && !self.export_dialog { "Exporting…" }
                        else if self.export_outcome.is_some() && !self.export_dialog { "Export result" }
                        else { "Export" })
                    .when_some(export_badge, |button, key| button.child(
                        div()
                            .font_weight(FontWeight::NORMAL)
                            .text_size(t::ui(t::META))
                            .child(key),
                    ))), "title_export")
                    .on_click(cx.listener(|this, _, window, cx| {
                        window.focus(&this.focus);
                        this.toggle_export_dialog();
                        this.chrome.search_active = false;
                        cx.notify();
                    })),
            )
            .child(
                self.chrome.measured.target(dock_button(t::icon_control(
                    ("dock-library", usize::from(library_open)), Icon::Library, library_open,
                ), library_open).tooltip(t::measured_tip(&library_tip, &self.chrome.measured)), "toggle_library")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.toggle_dock(SidePanel::Library, window);
                        cx.notify();
                    })),
            )
            .child(
                self.chrome.measured.editor_action(dock_button(text_button(("toggle-chat", usize::from(chat_open)), "Chat"), chat_open)
                    .tooltip(t::measured_tip(if chat_open { "Hide Chat (⌘⇧J)" } else { "Show Chat (⌘⇧J)" }, &self.chrome.measured)),
                    "toggle_chat", cx, Preview::toggle_chat),
            )
            .child(
                self.chrome.measured.target(dock_button(t::icon_control(
                    ("toggle-inspector", usize::from(inspector_open)), Icon::Panel, inspector_open,
                ), inspector_open).tooltip(t::measured_tip(if inspector_open { "Hide Inspector" } else { "Show Inspector" }, &self.chrome.measured)), "toggle_inspector")
                .on_click(cx.listener(|this, _, window, cx| {
                    this.toggle_dock(SidePanel::Inspector, window);
                    cx.notify();
                })),
            )
    }

    pub fn toggle_dock(&mut self, panel: SidePanel, window: &mut Window) {
        let width = f32::from(window.viewport_size().width);
        let open = !self.chrome.panel_open(panel, width);
        self.chrome.set_panel(panel, width, open);
        window.focus(&self.focus);
    }

    pub fn reveal_inspector(&mut self, panel: panels::Panel, window: &Window) {
        self.panel = Some(panel);
        self.chrome.set_panel(SidePanel::Inspector, f32::from(window.viewport_size().width), true);
        self.reveal_selected_track(window);
    }

    pub fn status_notice(&self, info: Option<String>, width: f32, height: f32, cx: &mut Context<Self>) -> AnyElement {
        let audio = self.audio_error.as_ref();
        let status = info.filter(|note| note != "saved" && self.blocked_row(height).is_none()
            && self.export_settings.confirmed.is_none()
            && !note.starts_with("Transcription failed:")
            && self.export_outcome.as_ref().is_none_or(|outcome| outcome.status() != *note));
        if status.is_none() && audio.is_none() {
            return div().into_any_element();
        }
        let technical = status.as_deref().filter(|note| note.contains(['\n', ':', '/']) || note.chars().count() > 60);
        let label = match (status.as_deref(), technical) {
            (Some(note), None) => note,
            (Some(note), Some(_)) if note.starts_with("exported ") => "Export complete",
            (Some(note), Some(_)) if note.starts_with("timeline.tsx") => "Timeline changes couldn’t be applied",
            (Some(note), Some(_)) => note.split_once(": ").map_or("Editor message", |(title, _)| {
                if title.contains(['/','\n']) { "Editor message" } else { title }
            }),
            _ => "Audio unavailable",
        };
        let detail = technical.or(audio.map(String::as_str));
        let (background, accent) = status_palette(status.as_deref());
        div().id("editor-status").absolute()
            .bottom(px(self.timeline_extent(width, height) + self.chrome.zoomed_ui_width(t::MD)))
            .left(t::ui(t::RAIL_W + t::MD)).max_w(t::ui(340.)).py(t::ui(t::XS)).px(t::ui(t::MD))
            .occlude().shadow_lg().rounded(t::ui(t::MD)).border_1().border_color(gpui::rgba(t::BORDER_STRONG))
            .bg(rgb(background)).text_color(rgb(t::SECONDARY)).text_size(t::ui(t::META))
            .when_some(accent, |banner, accent| banner.border_color(rgb(accent)))
            .child(self.chrome.measured.mark("editor_status"))
            .child(flex_row().child(div().min_w(px(0.)).truncate().child(label.to_owned()))
                .when_some(detail, |r, detail| r.child(self.notice_details_button("status", detail, cx)))
                .when(status.is_some(), |r| r.child(t::keyboard_button(text_button("dismiss-notice", "Dismiss").h(t::ui(20.)).px(t::ui(t::XS)))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.note = None;
                        this.notice_details = None;
                        window.focus(&this.focus);
                        cx.notify();
                    })))))
            .when_some(detail.filter(|detail| self.details_open("status", detail)), |r, detail| r.child(self.notice_detail(detail)))
            .into_any_element()
    }

    pub fn details_open(&self, source: &'static str, detail: &str) -> bool {
        self.notice_details.as_ref().is_some_and(|(open_source, open_detail)| {
            *open_source == source && open_detail == detail
        })
    }

    pub fn notice_details_button(&self, source: &'static str, detail: &str, cx: &Context<Self>) -> gpui::Stateful<Div> {
        let open = self.details_open(source, detail);
        let detail = detail.to_owned();
        self.chrome.measured.target(t::keyboard_button(ghost_button("notice-details",
            if open { "Hide details" } else { "Details" }).h(t::ui(20.)).px(t::ui(t::XS))), "notice_details")
            .on_click(cx.listener(move |this, _, window, cx| {
                this.notice_details = (!this.details_open(source, &detail)).then(|| (source, detail.clone()));
                window.focus(&this.focus);
                cx.notify();
            }))
    }

    pub fn notice_detail(&self, detail: &str) -> gpui::Stateful<Div> {
        div().id("notice-technical-detail").relative().max_h(t::ui(96.)).overflow_y_scroll()
            .py(t::ui(t::XS)).text_color(rgb(t::SECONDARY)).font_family(self.chrome.fonts.mono.clone())
            .text_size(t::ui(t::META)).child(self.chrome.measured.mark("notice_detail_body")).child(detail.to_owned())
    }

    pub fn help_bar(&self, cx: &mut Context<Self>) -> AnyElement {
        if !self.chrome.help {
            return div().into_any_element();
        }
        let query = self.chrome.help_query.text.trim();
        let matches: Vec<_> = crate::project_menus::palette_matches(
            cx.global::<crate::x2_bindings::Bindings>(),
            &self.chrome.help_query.text,
        ).collect();
        let selected = self.chrome.help_selected.min(matches.len().saturating_sub(1));
        div()
            .id("keyboard-shortcuts").track_scroll(&self.chrome.help_scroll).absolute().top(t::ui(t::TITLE_H + t::SM))
            .right(t::ui(t::MD)).w(t::ui(370.)).max_h(t::ui(490.)).overflow_y_scroll()
            .occlude().shadow_lg().rounded(t::ui(t::MD)).border_1()
            .border_color(gpui::rgba(t::BORDER_STRONG))
            .bg(rgb(t::DIALOG))
            .px(t::ui(t::XL))
            .py(t::ui(t::MD))
            .text_size(t::ui(t::UI))
            .child(self.chrome.measured.mark("shortcuts_body"))
            .child(heading("Commands"))
            .child(
                div().relative().mb(t::ui(t::SM)).px(t::ui(t::SM)).py(t::ui(t::XS))
                    .rounded(t::ui(t::SM)).bg(rgb(t::SUNKEN))
                    .border_1().border_color(rgb(t::FIELD_EDGE))
                    .text_color(rgb(if self.chrome.help_query.text.is_empty() { t::SEARCH_HINT } else { t::TEXT }))
                    .child(self.chrome.measured.mark("shortcut_search"))
                    .child(if self.chrome.help_query.text.is_empty() {
                        "Search commands…".into()
                    } else {
                        self.chrome.help_query.text.clone()
                    }),
            )
            .when(matches.is_empty(), |panel| {
                panel.child(
                    div().py(t::ui(t::SM)).text_color(rgb(t::SECONDARY))
                        .child(format!("No commands match \"{query}\".")),
                )
            })
            .children(matches.into_iter().enumerate().map(|(index, row)| {
                let active = index == selected;
                let action = row.action;
                let button = t::keyboard_button(
                    flex_row()
                        .id(("palette-row", index))
                        .w_full()
                        .min_h(t::ui(t::MENU_ROW))
                        .px(t::ui(t::SM))
                        .rounded(t::ui(t::SM))
                        .gap(t::ui(t::SM))
                        .cursor_pointer()
                        .hover(|s| s.bg(rgb(t::RAISED)))
                        .active(|s| s.bg(rgb(t::ACCENT)))
                        .child(div().text_color(rgb(t::SECONDARY)).min_w(t::ui(110.)).child(row.group))
                        .child(div().flex_1().min_w(px(0.)).truncate().text_color(rgb(t::TEXT)).child(row.label))
                        .when(row.key != "Unassigned", |el| {
                            el.child(div().flex_none().text_color(rgb(t::SECONDARY)).child(row.key))
                        }),
                )
                .when(active, |el| el.bg(rgb(t::INTERACTION_TINT)).border_color(rgb(t::SELECTION)));
                self.chrome.measured.editor_action(
                    button,
                    format!("shortcut:{}", row.label),
                    cx,
                    move |this, window, cx| {
                        this.run_palette_action(action, window, cx);
                        cx.notify();
                    },
                )
            }))
            .into_any_element()
    }

    pub fn workspace(&mut self, width: f32, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let layout_width = self.chrome.layout_width(width);
        let compact = self.chrome.compact_for_zoom(width);
        let (library_open, right_panel) = self.chrome.panels.workspace_sides(layout_width);
        let active_drawer = self.chrome.active_drawer(width);
        if !library_open {
            self.hide_library_cards();
        }
        let right = right_panel.map(|panel| {
            let panel_width = self.chrome.panel_width(panel);
            let body = if panel == SidePanel::Inspector {
                self.inspector(self.chrome.zoomed_ui_width(panel_width),
                    f32::from(window.viewport_size().height) / self.chrome.editor_zoom.scale() <= 620., window, cx)
            } else {
                self.chat_panel(self.chrome.zoomed_ui_width(panel_width), window, cx)
            };
            (panel, panel_width, body)
        });
        div()
            .relative()
            .flex_1()
            .min_h(px(0.))
            .flex()
            .overflow_hidden()
            .child(self.library_rail(width, cx))
            .when(library_open, |row| {
                let width = self.chrome.zoomed_ui_width(self.chrome.panel_width(SidePanel::Library));
                let panel = self.media_browser(width, window, cx);
                row.child(self.resizable_panel(SidePanel::Library, width, panel, true, cx, compact))
            })
            .child(self.picture_area(active_drawer, library_open, cx))
            .children(self.scope_dock(window, cx))
            .when_some(right, |row, (panel, panel_width, body)| {
                let width = self.chrome.zoomed_ui_width(panel_width);
                row.child(self.resizable_panel(panel, width, body, false, cx, compact))
            })
            .child(self.panel_resize_events(cx))
    }

    fn resizable_panel(
        &self, panel: SidePanel, width: f32, body: AnyElement, left_edge: bool,
        cx: &mut Context<Self>, compact: bool,
    ) -> Div {
        let handle = self.chrome.measured.mark(format!("resize_panel_{panel:?}"));
        let panel_key: usize = match panel { SidePanel::Library => 0, SidePanel::Inspector => 1, SidePanel::Chat => 2 };
        let handle = t::keyboard_button(div().id(("resize-panel", panel_key)).flex_none().w(px(PANEL_DIVIDER_W)).h_full()
            .cursor_col_resize().relative().child(handle))
            .child(div().absolute().top_0().bottom_0().left(px(3.)).w(px(1.))
                .bg(gpui::rgba(t::BORDER_STRONG)))
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                let start = f32::from(event.position.x);
                this.chrome.resize_panel = Some((panel, start, this.chrome.panel_width(panel)));
                cx.notify();
            }))
            .on_key_down(cx.listener(move |this, event: &gpui::KeyDownEvent, _, cx| {
                let key = event.keystroke.key.as_str();
                let delta = match (left_edge, key) {
                    (true, "right") | (false, "left") => 16.,
                    (true, "left") | (false, "right") => -16.,
                    _ => return,
                } * if event.keystroke.modifiers.shift { 2. } else { 1. };
                let next = this.chrome.panel_width(panel) + delta;
                this.chrome.set_panel_width(panel, next);
                if let Err(error) = this.chrome.panel_widths.store(panel) {
                    this.note = Some(format!("Could not save panel width: {error:#}"));
                }
                cx.stop_propagation();
                cx.notify();
            }));
        let row = div().flex().flex_none().h_full();
        let body = if left_edge {
            row.child(body).child(handle)
        } else {
            row.child(handle).child(body)
        };
        if compact { self.drawer(panel, width + PANEL_DIVIDER_W + 2., body.into_any_element(), cx) } else { body }
    }

    fn panel_resize_events(&self, cx: &Context<Self>) -> impl IntoElement {
        let entity = cx.entity().downgrade();
        canvas(|_, _, _| (), move |_, (), window, _| {
            let mover = entity.clone();
            window.on_mouse_event(move |event: &gpui::MouseMoveEvent, phase, _, cx| {
                if phase != gpui::DispatchPhase::Capture || event.pressed_button != Some(MouseButton::Left) { return; }
                if let Some(entity) = mover.upgrade() {
                    entity.update(cx, |this, cx| {
                        let Some((panel, start, initial)) = this.chrome.resize_panel else { return; };
                        let direction = if panel == SidePanel::Library { 1. } else { -1. };
                        let scale = this.chrome.editor_zoom.scale();
                        this.chrome.set_panel_width(panel, initial + direction * (f32::from(event.position.x) - start) / scale);
                        cx.notify();
                    });
                }
            });
            let release = entity.clone();
            window.on_mouse_event(move |event: &gpui::MouseUpEvent, phase, _, cx| {
                if phase != gpui::DispatchPhase::Capture || event.button != MouseButton::Left { return; }
                if let Some(entity) = release.upgrade() {
                    entity.update(cx, |this, cx| {
                        if let Some((panel, _, _)) = this.chrome.resize_panel.take() {
                            if let Err(error) = this.chrome.panel_widths.store(panel) {
                                this.note = Some(format!("Could not save panel width: {error:#}"));
                            }
                            cx.notify();
                        }
                    });
                }
            });
        }).absolute().size(px(0.))
    }

    fn drawer(&self, dock: SidePanel, width: f32, panel: AnyElement, cx: &mut Context<Self>) -> Div {
        div().w(px(width)).h_full().flex_none().flex().flex_col().overflow_hidden().relative()
            .bg(rgb(t::SUNKEN)).border_color(gpui::rgba(t::BORDER_STRONG)).border_x_1()
            .child(self.chrome.measured.mark("drawer"))
            .child(flex_row().h(t::ui(31.)).flex_none().px(t::ui(t::MD)).justify_between()
                .bg(rgb(t::RAISED)).text_color(rgb(t::SECONDARY)).text_size(t::ui(t::META))
                .child("DRAWER")
                .child(self.chrome.measured.target(t::keyboard_button(text_button("drawer-close", "Close ×")
                    .h(t::ui(28.))).tooltip(t::tip("Close drawer (Esc)")), "drawer_close")
                    .on_click(cx.listener(move |this, _, window, cx| { this.toggle_dock(dock, window); cx.notify(); }))))
            .child(div().flex_1().min_h(px(0.)).child(panel))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f1_stage_stays_clear_of_open_panels_and_transport() {
        use crate::timeline::{self, Density};
        use crate::timeline_ui::{timeline_panel_height, timeline_region_height};
        let mut project = crate::tests::project();
        project.tracks = vec![project.tracks[0].clone(); 8];
        for (width, height, min_picture_h) in [(840., 560., 170.), (1280., 900., 400.)] {
            for dock in [SidePanel::Chat, SidePanel::Inspector] {
                let mut panels = Panels::default();
                panels.set(dock, width, true);
                let (library, right) = panels.workspace_sides(width);
                assert_eq!(right, Some(dock));
                assert_eq!(library, width == 1280.);
                let left = t::RAIL_W + if library { t::LIBRARY_W } else { 0. };
                let right_edge = width - t::INSPECTOR_W;
                let density = Density::for_height(height);
                let panel = timeline_panel_height(height, None, || timeline::height(&project, density),
                    timeline::rows(&project, density).map(|(top, h)| t::RULER_H + top + h), false);
                let bottom = height - timeline_region_height(Some(panel), t::TOOLBAR_H, 1.);
                let picture = crate::canvas::fitted_stage(
                    Bounds {
                        origin: gpui::point(px(left), px(t::TITLE_H)),
                        size: gpui::size(px(right_edge - left), px(bottom - t::TITLE_H)),
                    },
                    Chrome::compact(width), (1920, 1080),
                );
                assert!(picture.origin.x > px(left) && picture.origin.x + picture.size.width < px(right_edge));
                assert!(picture.origin.y > px(t::TITLE_H) && picture.origin.y + picture.size.height < px(bottom));
                assert!(picture.size.height >= px(min_picture_h), "{width}x{height}, {dock:?}: {picture:?}");
            }
        }
    }

    #[test]
    fn chat_replaces_inspector_without_displacing_library() {
        let mut panels = Panels::default();
        panels.set(SidePanel::Chat, 1280., true);
        assert!(panels.open(SidePanel::Chat, 1280.));
        assert!(!panels.open(SidePanel::Inspector, 1280.));
        assert!(panels.open(SidePanel::Library, 1280.));
        panels.set(SidePanel::Inspector, 1280., true);
        assert!(panels.open(SidePanel::Inspector, 1280.));
        assert!(!panels.open(SidePanel::Chat, 1280.));
        panels.set(SidePanel::Chat, 1280., true);
        panels.set(SidePanel::Chat, 1280., false);
        assert!(panels.open(SidePanel::Inspector, 1280.));
    }

    #[test]
    fn compact_drawers_reopen_and_never_change_wide_preferences() {
        let mut panels = Panels::default();
        assert!(!panels.open(SidePanel::Inspector, 840.));
        panels.set(SidePanel::Library, 840., true);
        assert!(panels.open(SidePanel::Library, 840.));
        panels.set(SidePanel::Chat, 840., true);
        assert!(!panels.open(SidePanel::Library, 840.));
        assert!(panels.open(SidePanel::Chat, 840.));
        panels.set(SidePanel::Inspector, 840., true);
        assert!(panels.open(SidePanel::Inspector, 840.));
        assert!(!panels.open(SidePanel::Chat, 840.));
        assert!(panels.open(SidePanel::Library, 1280.));
        assert!(panels.open(SidePanel::Inspector, 1280.));
    }

    #[test]
    fn escape_dismisses_only_the_current_compact_drawer_across_resize() {
        let mut chrome = Chrome::new(t::Fonts { ui: "System".into(), mono: "Menlo".into() });
        chrome.set_panel(SidePanel::Chat, 840., true);
        chrome.dismiss_drawer(1280.);
        assert_eq!(chrome.active_drawer(840.), Some(SidePanel::Chat));
        chrome.dismiss_drawer(840.);
        assert_eq!(chrome.active_drawer(840.), None);
        assert!(chrome.panel_open(SidePanel::Inspector, 1280.));
    }

    #[test]
    fn panel_widths_are_user_scoped_clamped_and_round_trip() {
        let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let home = std::env::temp_dir().join(format!("plastic-panel-test-{}-{nonce}", std::process::id()));
        let path = panel_widths_path_at(&home).join("library.json");
        assert!(path.starts_with(&home));
        let mut widths = PanelWidths::default();
        widths.set(SidePanel::Library, 900.);
        widths.set(SidePanel::Inspector, 320.);
        widths.set(SidePanel::Chat, 352.);
        assert_eq!(widths.get(SidePanel::Library), LIBRARY_WIDTH_RANGE.1);
        assert_eq!(widths.get(SidePanel::Inspector), 320.);
        assert_eq!(widths.get(SidePanel::Chat), 352.);
        crate::app::atomic_json(&path, &serde_json::json!({ "width": widths.get(SidePanel::Library) })).unwrap();
        let inspector_path = panel_widths_path_at(&home).join("inspector.json");
        crate::app::atomic_json(&inspector_path, &serde_json::json!({ "width": widths.get(SidePanel::Inspector) })).unwrap();
        let chat_path = panel_widths_path_at(&home).join("chat.json");
        crate::app::atomic_json(&chat_path, &serde_json::json!({ "width": widths.get(SidePanel::Chat) })).unwrap();
        assert_eq!(read_panel_width(&path, "width", t::LIBRARY_W, LIBRARY_WIDTH_RANGE), LIBRARY_WIDTH_RANGE.1);
        assert_eq!(read_panel_width(&inspector_path, "width", t::INSPECTOR_W, INSPECTOR_WIDTH_RANGE), 320.);
        assert_eq!(read_panel_width(&chat_path, "width", t::INSPECTOR_W, INSPECTOR_WIDTH_RANGE), 352.);
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn search_stops_consuming_editor_shortcuts_when_resize_hides_library() {
        let mut chrome = Chrome::new(t::Fonts { ui: "System".into(), mono: "Menlo".into() });
        chrome.search_active = true;
        chrome.search.text = "camera".into();
        assert!(chrome.search_receives_keys(1280.));
        assert!(!chrome.search_receives_keys(840.));
        assert!(!chrome.search_receives_keys(1280.));
        assert_eq!(chrome.search.text, "camera");
    }

    #[test]
    fn dock_compactness_uses_effective_width_at_zoom_endpoints() {
        let mut chrome = Chrome::new(t::Fonts { ui: "System".into(), mono: "Menlo".into() });
        chrome.editor_zoom = crate::editor_zoom::EditorZoom::from_ticks(6);
        assert!(chrome.compact_for_zoom(840.));
        assert!(chrome.layout_width(840.) < 500.);
        chrome.editor_zoom = crate::editor_zoom::EditorZoom::from_ticks(-6);
        assert!(!chrome.compact_for_zoom(840.));
        assert!(chrome.layout_width(840.) > COMPACT_WIDTH);
    }

    #[test]
    fn selecting_first_command_resets_scroll_to_top() {
        let mut chrome = Chrome::new(t::Fonts { ui: "System".into(), mono: "Menlo".into() });
        chrome.select_command(12);
        chrome.help_scroll.set_offset(gpui::point(px(0.), px(-240.)));
        chrome.select_command(0);
        assert_eq!(chrome.help_selected, 0);
        assert_eq!(chrome.help_scroll.offset(), gpui::point(px(0.), px(0.)));
    }
}

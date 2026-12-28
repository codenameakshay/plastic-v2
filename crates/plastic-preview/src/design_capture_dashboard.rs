use super::*;

pub(crate) struct View(gpui::Entity<Dashboard>);

impl View {
    pub(crate) fn new(root: PathBuf, fonts: t::Fonts, settings: bool, focus: bool,
        window: &mut Window, cx: &mut App) -> Self
    {
        Self(cx.new(|cx| {
            let mut view = Dashboard {
                root, rows: Vec::new(), search: TextField::new("", false),
                search_focus: cx.focus_handle(), selection: Selection::default(),
                pending_delete: Vec::new(), busy: false, storage: None, rename: None,
                rename_focus: cx.focus_handle(), notice: None, show_settings: settings,
                notice_details: false, project_menu: None, library_error: None, library_menu: false,
                selection_mode: false, thumbnails: Default::default(), thumbnail_loading: false,
                project_scroll: Default::default(),
                settings_scroll: Default::default(), settings_section: 0,
                agent_tools: Default::default(), remote: Default::default(), onboarding: u5_settings::Onboarding::at(None),
                onboarding_error: None, fonts, agent_panel: settings.then(AgentPanel::open),
            };
            view.refresh();
            if focus {
                window.focus(&view.search_focus);
            }
            view
        }))
    }

    pub(crate) fn state(&self, window: &Window, cx: &App) -> &'static str {
        let view = self.0.read(cx);
        if view.show_settings { "settings" }
        else if view.notice.is_some() || view.library_error.is_some() { "dashboard-error" }
        else if view.rows.is_empty() { "dashboard-empty" }
        else if view.rows.iter().filter_map(|row| row.thumbnail.as_ref())
            .any(|source| !view.thumbnails.contains_key(source)) { "dashboard-loading" }
        else if view.search_focus.is_focused(window) { "dashboard-focus" }
        else { "dashboard-populated" }
    }

    pub(crate) fn element(&self) -> gpui::AnyView {
        self.0.clone().into()
    }
}

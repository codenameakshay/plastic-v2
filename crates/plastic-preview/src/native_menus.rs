use gpui::{App, KeyBinding, Menu, MenuItem};

gpui::actions!(menu, [QuitEditor]);
#[cfg(target_os = "macos")]
gpui::actions!(menu, [AppKitItem]);

#[derive(gpui::Action, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[action(namespace = menu, no_json)]
enum HelpLink {
    #[default]
    Website,
    ReportIssue,
    WhatsNew,
}

impl HelpLink {
    const fn shortcut(self) -> Option<&'static str> {
        match self {
            Self::ReportIssue => Some("cmd-shift-b"),
            _ => None,
        }
    }

    fn open(self, open_url: impl FnOnce(&str)) {
        open_url(match self {
            Self::Website => "https://github.com/codenameakshay/plastic-v2",
            Self::ReportIssue => "https://github.com/codenameakshay/plastic-v2/issues/new",
            Self::WhatsNew => "https://github.com/codenameakshay/plastic-v2/releases",
        });
    }
}

pub(super) fn install(cx: &mut App) -> Vec<Menu> {
    cx.bind_keys([HelpLink::Website, HelpLink::ReportIssue, HelpLink::WhatsNew]
        .into_iter().filter_map(|action| action.shortcut().map(|key| KeyBinding::new(key, action, None))));
    cx.bind_keys([KeyBinding::new("cmd-q", QuitEditor, None)]);
    cx.on_action(|link: &HelpLink, cx| link.open(|url| cx.open_url(url)));
    let mut file = super::project_menus::file_items(cx);
    file.extend([MenuItem::separator(), MenuItem::action("Export Frame…", super::frame_export::ExportFrame)]);
    #[cfg(target_os = "macos")]
    let mut menus = mac::menus();
    #[cfg(not(target_os = "macos"))]
    let mut menus = Vec::<Menu>::new();
    menus.insert(usize::from(!menus.is_empty()), Menu {
        name: "File".into(),
        items: file,
    });
    menus.insert(if cfg!(target_os = "macos") { 2 } else { 1 }, Menu {
        name: "Edit".into(),
        items: crate::text_commands::TextMenu::items(),
    });
    let zoom = crate::editor_zoom::items(cx);
    if let Some(view) = menus.iter_mut().find(|menu| menu.name == "View") {
        view.items.push(MenuItem::separator());
        view.items.extend(zoom);
    } else {
        menus.push(Menu { name: "View".into(), items: zoom });
    }
    menus.extend([crate::playback_rate::menu(), help_menu()]);
    if crate::app::proof_build() {
        cx.set_global(ProofMenus(menus.iter().flat_map(|menu| menu.items.iter().filter_map(|item| {
            if let MenuItem::Action { name, action, .. } = item {
                Some((menu.name.to_string(), name.to_string(), action.boxed_clone()))
            } else {
                None
            }
        })).collect()));
    }
    menus
}

fn help_menu() -> Menu {
    Menu {
        name: "Help".into(),
        items: vec![
            MenuItem::action("Keyboard Shortcuts…", super::project_menus::ProjectMenu::Shortcuts),
            MenuItem::separator(),
            MenuItem::action("What's New", HelpLink::WhatsNew),
            MenuItem::action("Report an Issue…", HelpLink::ReportIssue),
            MenuItem::separator(),
            MenuItem::action("Plastic Website", HelpLink::Website),
        ],
    }
}

struct ProofMenus(Vec<(String, String, Box<dyn gpui::Action>)>);
impl gpui::Global for ProofMenus {}

pub(crate) fn registered_project_action(cx: &App, title: &str) -> Option<Box<dyn gpui::Action>> {
    cx.try_global::<ProofMenus>()?.0.iter()
        .find(|(_, name, action)| name == title && action.as_any().is::<crate::project_menus::ProjectMenu>())
        .map(|(_, _, action)| action.boxed_clone())
}

pub(crate) fn registered_editor_action(cx: &App, menu: &str, title: &str) -> Option<Box<dyn gpui::Action>> {
    match menu {
        "Edit" if matches!(title, "Undo" | "Redo" | "Cut" | "Copy" | "Paste" | "Select All") => {}
        "View" if matches!(title, "Zoom In" | "Zoom Out" | "Actual Size") => {}
        "Playback" => {}
        _ => return None,
    }
    cx.try_global::<ProofMenus>()?.0.iter()
        .find(|(group, name, _)| group == menu && name == title)
        .map(|(_, _, action)| action.boxed_clone())
}

#[cfg(target_os = "macos")]
pub(super) mod mac {
    use super::*;
    use crate::background_window::objc::{Id, get, get_id, sel, send, set, string};
    use std::ffi::CStr;
    use std::ptr::null_mut;

    const CMD: usize = 1 << 20;
    const SHIFT: usize = 1 << 17;
    const OPTION: usize = 1 << 19;
    const CTRL: usize = 1 << 18;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(super) enum Target {
        Application,
        Responder,
        ServicesMenu,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(super) struct Item {
        pub title: &'static str,
        pub key: &'static str,
        pub modifiers: usize,
        pub target: Target,
        pub selector: &'static CStr,
    }

    const fn item(title: &'static str, key: &'static str, modifiers: usize, target: Target,
        selector: &'static CStr) -> Item {
        Item { title, key, modifiers, target, selector }
    }

    use Target::*;
    const APP: &[Item] = &[
        item("About Plastic", "", 0, Application, c"orderFrontStandardAboutPanel:"),
        item("Services", "", 0, ServicesMenu, c"setServicesMenu:"),
        item("Hide Plastic", "h", CMD, Application, c"hide:"),
        item("Hide Others", "h", CMD | OPTION, Application, c"hideOtherApplications:"),
        item("Show All", "", 0, Application, c"unhideAllApplications:"),
    ];
    const VIEW: &[Item] = &[
        item("Enter Full Screen", "f", CMD | CTRL, Responder, c"toggleFullScreen:"),
    ];
    const WINDOW: &[Item] = &[
        item("Minimize", "m", CMD, Responder, c"performMiniaturize:"),
        item("Zoom", "", 0, Responder, c"performZoom:"),
        item("Bring All to Front", "", 0, Application, c"arrangeInFront:"),
    ];
    pub(super) const GROUPS: [(&str, &[Item]); 3] = [("Plastic", APP), ("View", VIEW), ("Window", WINDOW)];

    pub(super) fn menus() -> Vec<Menu> {
        GROUPS.iter().map(|&(name, specs)| {
            let mut items: Vec<_> = specs.iter().map(|spec| {
                if spec.target == ServicesMenu {
                    // GPUI 0.2.2 passes the NSMenuItem, not its submenu, to setServicesMenu:.
                    MenuItem::submenu(Menu { name: spec.title.into(), items: vec![] })
                } else {
                    MenuItem::action(spec.title, AppKitItem)
                }
            }).collect();
            match name {
                "Plastic" => items.extend([
                    MenuItem::separator(),
                    MenuItem::action("Settings…", crate::project_menus::ProjectMenu::Settings),
                    MenuItem::separator(),
                    MenuItem::action("Quit Plastic", QuitEditor),
                ]),
                "Window" => items.extend(crate::project_menus::window_items()),
                _ => {}
            }
            Menu { name: name.into(), items }
        }).collect()
    }

    impl Item {
        // The caller owns an AppKit menu item. Only Services needs an
        // immediate NSApplication request; other effects are responder actions.
        pub(super) unsafe fn install(self, entry: Id, app: Id, register_services: impl FnOnce(&CStr, Id)) {
            unsafe {
                if self.target == ServicesMenu {
                    register_services(self.selector, get(entry, c"submenu"));
                } else {
                    let target = if self.target == Application { app } else { null_mut() };
                    send(entry, c"setTarget:", target);
                    set(entry, c"setAction:", sel(self.selector));
                    send(entry, c"setKeyEquivalent:", string(self.key));
                    set(entry, c"setKeyEquivalentModifierMask:", self.modifiers);
                }
            }
        }
    }

    pub(crate) fn finish_install() {
        // Called from GPUI's main-thread launch callback, after setMainMenu:.
        unsafe {
            let app = crate::background_window::objc::application();
            let main = get(app, c"mainMenu");
            for (name, specs) in GROUPS {
                let menu = get(find(main, name), c"submenu");
                for spec in specs {
                    let entry = find(menu, spec.title);
                    spec.install(entry, app, |selector, submenu| send(app, selector, submenu));
                }
            }
            let edit = get(find(main, "Edit"), c"submenu");
            for item in crate::text_commands::TextMenu::items() {
                if let MenuItem::Action { name, action, .. } = item {
                    let action = action.as_any().downcast_ref::<crate::text_commands::TextMenu>()
                        .expect("Edit menu contains text commands");
                    let shortcut = gpui::Keystroke::parse(action.shortcut()).expect("valid Edit menu shortcut");
                    let entry = find(edit, &name);
                    send(entry, c"setKeyEquivalent:", string(&shortcut.key));
                    set(entry, c"setKeyEquivalentModifierMask:",
                        CMD | if shortcut.modifiers.shift { SHIFT } else { 0 });
                }
            }
        }
    }

    unsafe fn find(menu: Id, title: &str) -> Id {
        let item = unsafe { get_id(menu, c"itemWithTitle:", string(title)) };
        assert!(!item.is_null(), "missing native menu item {title}");
        item
    }
}

#[cfg(test)]
#[path = "w3_menus_native.rs"]
mod w3_menus_native;

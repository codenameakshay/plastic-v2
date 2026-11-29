use super::*;

fn link(title: &str, key: Option<&str>, url: &str) {
    let menu = help_menu();
    assert_eq!(menu.name, "Help");
    let picked = menu.items.iter().find_map(|item| match item {
        MenuItem::Action { name, action, .. } if name.as_ref() == title =>
            action.as_any().downcast_ref::<HelpLink>(),
        _ => None,
    }).expect("enabled Help action");
    assert_eq!(picked.shortcut(), key);
    let mut requests = Vec::new();
    picked.open(|url| requests.push(url.to_owned()));
    assert_eq!(requests, [url]);
}

#[test]
fn website_requests_the_plastic_home() {
    link("Plastic Website", None, "https://github.com/codenameakshay/plastic-v2");
}

#[test]
fn report_issue_requests_the_tracker_form() {
    link("Report an Issue…", Some("cmd-shift-b"), "https://github.com/codenameakshay/plastic-v2/issues/new");
}

#[test]
fn whats_new_requests_the_release_notes() {
    link("What's New", None, "https://github.com/codenameakshay/plastic-v2/releases");
}

#[cfg(target_os = "macos")]
mod appkit {
    use super::*;
    use super::mac::{GROUPS, Item, Target};
    use crate::background_window::objc::{Id, get, sel, send, string};
    use std::ffi::{CStr, c_char, c_void};

    #[link(name = "objc")]
    unsafe extern "C" {
        fn objc_getClass(name: *const c_char) -> *mut c_void;
        fn class_getInstanceMethod(class: *mut c_void, selector: *const c_void) -> *mut c_void;
        fn objc_msgSend();
    }

    // No NSApplication/NSWindow instances: check the AppKit selector and
    // receiver contract without asking the actual desktop to perform it.
    fn implemented_by(class: &CStr, selector: &CStr) {
        let method = unsafe {
            let class = objc_getClass(class.as_ptr());
            assert!(!class.is_null());
            class_getInstanceMethod(class, crate::background_window::objc::sel(selector))
        };
        assert!(!method.is_null(), "AppKit does not implement {selector:?} on {class:?}");
    }

    fn model_item(group: &str, title: &str) -> Item {
        let menus = mac::menus();
        let menu = menus.iter().find(|menu| menu.name.as_ref() == group).unwrap();
        let spec = GROUPS.iter().find(|(name, _)| *name == group).unwrap().1
            .iter().find(|spec| spec.title == title).unwrap();
        assert!(menu.items.iter().any(|entry| match entry {
            MenuItem::Action { name, action, .. } => name.as_ref() == title && action.as_any().is::<AppKitItem>(),
            MenuItem::Submenu(menu) => menu.name.as_ref() == title,
            _ => false,
        }));
        *spec
    }

    fn with_item(group: &str, title: &str, test: impl FnOnce(Item, Id, Id)) {
        let spec = model_item(group, title);
        // Detached menu items and an inert target: never initialize
        // NSApplication or send an action to the actual desktop.
        unsafe {
            let pool = get(objc_getClass(c"NSAutoreleasePool".as_ptr()), c"new");
            let entry = get(objc_getClass(c"NSMenuItem".as_ptr()), c"new");
            let target = get(objc_getClass(c"NSObject".as_ptr()), c"new");
            struct Release(Id, &'static CStr);
            impl Drop for Release {
                fn drop(&mut self) {
                    unsafe {
                        let call: unsafe extern "C" fn(Id, *const c_void) =
                            std::mem::transmute(objc_msgSend as *const ());
                        call(self.0, sel(self.1));
                    }
                }
            }
            let _pool = Release(pool, c"drain");
            let _target = Release(target, c"release");
            let _entry = Release(entry, c"release");
            assert!(!entry.is_null() && !target.is_null());
            send(entry, c"setTitle:", string(spec.title));
            test(spec, entry, target);
            assert_eq!(CStr::from_ptr(get(get(entry, c"title"), c"UTF8String").cast()).to_str().unwrap(), title);
            let enabled: unsafe extern "C" fn(Id, *const c_void) -> bool =
                std::mem::transmute(objc_msgSend as *const ());
            assert!(enabled(entry, sel(c"isEnabled")));
        }
    }

    fn action(group: &str, title: &str, target: Target, selector: &'static CStr, key: &'static str, modifiers: usize) {
        with_item(group, title, |spec, entry, app| unsafe {
            spec.install(entry, app, |_, _| panic!("not a Services item"));
            assert_eq!(get(entry, c"target"), if target == Target::Application { app } else { std::ptr::null_mut() });
            assert_eq!(get(entry, c"action").cast_const(), sel(selector));
            assert_eq!(CStr::from_ptr(get(get(entry, c"keyEquivalent"), c"UTF8String").cast()).to_str().unwrap(), key);
            let mask: unsafe extern "C" fn(Id, *const c_void) -> usize =
                std::mem::transmute(objc_msgSend as *const ());
            assert_eq!(mask(entry, sel(c"keyEquivalentModifierMask")), modifiers);
        });
        implemented_by(if target == Target::Application { c"NSApplication" } else { c"NSWindow" }, selector);
    }

    #[test]
    fn hide_actions_target_nsapplication() {
        action("Plastic", "Hide Plastic", Target::Application, c"hide:", "h", 1 << 20);
        action("Plastic", "Hide Others", Target::Application, c"hideOtherApplications:", "h", (1 << 20) | (1 << 19));
        action("Plastic", "Show All", Target::Application, c"unhideAllApplications:", "", 0);
    }

    #[test]
    fn services_registers_an_appkit_populated_submenu() {
        with_item("Plastic", "Services", |spec, entry, app| unsafe {
            let submenu = get(objc_getClass(c"NSMenu".as_ptr()), c"new");
            assert!(!submenu.is_null());
            send(entry, c"setSubmenu:", submenu);
            get(submenu, c"autorelease");
            let submenu_action = get(entry, c"action");
            let mut registered = false;
            spec.install(entry, app, |selector, target| {
                assert_eq!(selector, c"setServicesMenu:");
                assert_eq!(target, submenu);
                registered = true;
            });
            assert!(registered);
            assert_eq!(get(entry, c"action"), submenu_action);
            assert_eq!(CStr::from_ptr(get(get(entry, c"keyEquivalent"), c"UTF8String").cast()), c"");
        });
        implemented_by(c"NSApplication", c"setServicesMenu:");
    }

    #[test]
    fn about_requests_the_standard_about_panel() {
        action("Plastic", "About Plastic", Target::Application, c"orderFrontStandardAboutPanel:", "", 0);
    }

    #[test]
    fn fullscreen_is_the_window_responder_request() {
        action("View", "Enter Full Screen", Target::Responder, c"toggleFullScreen:", "f", (1 << 20) | (1 << 18));
    }

    #[test]
    fn minimize_is_the_window_responder_request() {
        action("Window", "Minimize", Target::Responder, c"performMiniaturize:", "m", 1 << 20);
    }

    #[test]
    fn zoom_is_the_window_responder_request() {
        action("Window", "Zoom", Target::Responder, c"performZoom:", "", 0);
    }

    #[test]
    fn bring_all_requests_appkit_arrange_in_front() {
        action("Window", "Bring All to Front", Target::Application, c"arrangeInFront:", "", 0);
    }
}

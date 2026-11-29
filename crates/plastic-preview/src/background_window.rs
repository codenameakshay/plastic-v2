//! AppKit calls for the one window opened with `--no-activate`.
use std::ffi::{CString, c_char, c_void};

type Object = *mut c_void;
type Selector = *const c_void;

#[repr(C)]
#[derive(Clone, Copy)]
struct Point {
    x: f64,
    y: f64,
}

#[repr(C)]
struct Rect {
    origin: Point,
    size: Point,
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventCreateScrollWheelEvent2(
        source: Object,
        units: u32,
        wheels: u32,
        first: i32,
        second: i32,
        third: i32,
    ) -> Object;
    fn CGEventCreateMouseEvent(source: Object, ty: u32, location: Point, button: u32) -> Object;
    fn CGEventSetLocation(event: Object, location: Point);
    fn CGEventSetFlags(event: Object, flags: u64);
    fn CGMainDisplayID() -> u32;
    fn CGDisplayBounds(display: u32) -> Rect;
    fn CGWindowLevelForKey(key: i32) -> i32;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(object: Object);
}

#[link(name = "objc")]
unsafe extern "C" {
    fn objc_getClass(name: *const c_char) -> Object;
    fn sel_registerName(name: *const c_char) -> Selector;
    fn objc_msgSend();
}

pub(crate) fn application() -> Object {
    unsafe {
        let get: unsafe extern "C" fn(Object, Selector) -> Object =
            std::mem::transmute(objc_msgSend as *const ());
        get(
            objc_getClass(c"NSApplication".as_ptr()),
            sel_registerName(c"sharedApplication".as_ptr()),
        )
    }
}

pub(crate) mod objc {
    use super::{Object, Selector, objc_getClass, objc_msgSend, sel_registerName};
    use std::ffi::{CStr, CString, c_char};

    pub type Id = Object;
    pub(crate) use super::application;

    pub fn sel(name: &CStr) -> Selector {
        unsafe { sel_registerName(name.as_ptr()) }
    }

    pub unsafe fn get(receiver: Id, name: &CStr) -> Id {
        unsafe {
            let call: unsafe extern "C" fn(Id, Selector) -> Id =
                std::mem::transmute(objc_msgSend as *const ());
            call(receiver, sel(name))
        }
    }

    pub unsafe fn get_id(receiver: Id, name: &CStr, arg: Id) -> Id {
        unsafe {
            let call: unsafe extern "C" fn(Id, Selector, Id) -> Id =
                std::mem::transmute(objc_msgSend as *const ());
            call(receiver, sel(name), arg)
        }
    }

    pub unsafe fn set<T: Copy>(receiver: Id, name: &CStr, arg: T) {
        unsafe {
            let call: unsafe extern "C" fn(Id, Selector, T) =
                std::mem::transmute(objc_msgSend as *const ());
            call(receiver, sel(name), arg);
        }
    }

    pub unsafe fn send(receiver: Id, name: &CStr, arg: Id) {
        unsafe { set(receiver, name, arg) };
    }

    pub unsafe fn string(value: &str) -> Id {
        let value = CString::new(value).expect("native menu title has no null byte");
        unsafe {
            let call: unsafe extern "C" fn(Id, Selector, *const c_char) -> Id =
                std::mem::transmute(objc_msgSend as *const ());
            call(objc_getClass(c"NSString".as_ptr()), sel(c"stringWithUTF8String:"), value.as_ptr())
        }
    }
}

fn main_window() -> Object {
    unsafe {
        let get: unsafe extern "C" fn(Object, Selector) -> Object =
            std::mem::transmute(objc_msgSend as *const ());
        let windows = get(application(), sel_registerName(c"windows".as_ptr()));
        get(windows, sel_registerName(c"firstObject".as_ptr()))
    }
}

fn editor_view(window: Object) -> Object {
    unsafe {
        let get: unsafe extern "C" fn(Object, Selector) -> Object =
            std::mem::transmute(objc_msgSend as *const ());
        // GPUI adds its renderer as a child of NSWindow's content view.
        let content = get(window, sel_registerName(c"contentView".as_ptr()));
        let children = get(content, sel_registerName(c"subviews".as_ptr()));
        get(children, sel_registerName(c"firstObject".as_ptr()))
    }
}

pub fn is_key() -> bool {
    unsafe {
        let get: unsafe extern "C" fn(Object, Selector) -> bool =
            std::mem::transmute(objc_msgSend as *const ());
        get(main_window(), sel_registerName(c"isKeyWindow".as_ptr()))
    }
}

pub fn is_active_editor() -> bool {
    unsafe {
        let get: unsafe extern "C" fn(Object, Selector) -> bool =
            std::mem::transmute(objc_msgSend as *const ());
        get(application(), sel_registerName(c"isActive".as_ptr())) && is_key()
    }
}

const ACCESSORY: isize = 1;

pub fn make_accessory() -> anyhow::Result<()> {
    unsafe {
        let set: unsafe extern "C" fn(Object, Selector, isize) -> bool =
            std::mem::transmute(objc_msgSend as *const ());
        anyhow::ensure!(
            set(application(), sel_registerName(c"setActivationPolicy:".as_ptr()), ACCESSORY),
            "cannot remove the proof editor from the app switcher"
        );
    }
    Ok(())
}

pub fn is_click_through_accessory() -> bool {
    unsafe {
        let policy: unsafe extern "C" fn(Object, Selector) -> isize =
            std::mem::transmute(objc_msgSend as *const ());
        let ignores_mouse: unsafe extern "C" fn(Object, Selector) -> bool =
            std::mem::transmute(objc_msgSend as *const ());
        policy(application(), sel_registerName(c"activationPolicy".as_ptr())) == ACCESSORY
            && ignores_mouse(main_window(), sel_registerName(c"ignoresMouseEvents".as_ptr()))
    }
}

/// One below kCGDesktopWindowLevel, so the window sits under the desktop picture.
pub(crate) fn below_desktop_level() -> isize {
    unsafe { CGWindowLevelForKey(K_CG_DESKTOP_WINDOW_LEVEL_KEY) as isize - 1 }
}

const K_CG_DESKTOP_WINDOW_LEVEL_KEY: i32 = 2;

pub fn order_behind(proof_window: bool) {
    unsafe {
        let window = main_window();
        if proof_window {
            let set: unsafe extern "C" fn(Object, Selector, bool) =
                std::mem::transmute(objc_msgSend as *const ());
            set(window, sel_registerName(c"setIgnoresMouseEvents:".as_ptr()), true);
            // Below the desktop picture the user never sees the proof window,
            // but capture by window id still reads its own pixels.
            let level: unsafe extern "C" fn(Object, Selector, isize) =
                std::mem::transmute(objc_msgSend as *const ());
            level(window, sel_registerName(c"setLevel:".as_ptr()), below_desktop_level());
        }
        let send: unsafe extern "C" fn(Object, Selector, Object) =
            std::mem::transmute(objc_msgSend as *const ());
        send(
            window,
            sel_registerName(c"orderBack:".as_ptr()),
            std::ptr::null_mut(),
        );
    }
}

fn modifier_flags(mods: gpui::Modifiers) -> u64 {
    (u64::from(mods.shift) << 17) | (u64::from(mods.control) << 18) | (u64::from(mods.alt) << 19) | (u64::from(mods.platform) << 20)
}

/// GPUI's public key dispatcher only sends key-down. Focused buttons activate
/// on release, so deliver the complementary key-up to its native view.
pub fn key_up(key: &str, mods: gpui::Modifiers) -> anyhow::Result<()> {
    let (chars, code) = match key {
        "enter" => ("\r", 0x24),
        "tab" => ("\t", 0x30),
        "space" => (" ", 0x31),
        "backspace" => ("\u{7f}", 0x33),
        "escape" => ("\u{1b}", 0x35),
        "left" => ("\u{f702}", 0x7b),
        "right" => ("\u{f703}", 0x7c),
        "down" => ("\u{f701}", 0x7d),
        "up" => ("\u{f700}", 0x7e),
        "home" => ("\u{f729}", 0x73),
        "end" => ("\u{f72b}", 0x77),
        _ => (
            key,
            "asdfhgzxcv\0bqweryt123465=97-80]ou[ip\0lj'k;\\,/nm."
                .bytes()
                .position(|byte| Some(byte) == key.bytes().next())
                .unwrap_or(0) as u16,
        ),
    };
    let chars = CString::new(chars)?;
    unsafe {
        let window = main_window();
        let view = editor_view(window);
        if view.is_null() {
            return Ok(()); // Key down can close the editor.
        }
        let string: unsafe extern "C" fn(Object, Selector, *const c_char) -> Object =
            std::mem::transmute(objc_msgSend as *const ());
        let get_number: unsafe extern "C" fn(Object, Selector) -> isize =
            std::mem::transmute(objc_msgSend as *const ());
        let send: unsafe extern "C" fn(Object, Selector, Object) =
            std::mem::transmute(objc_msgSend as *const ());
        let make: unsafe extern "C" fn(
            Object,
            Selector,
            usize,
            Point,
            u64,
            f64,
            isize,
            Object,
            Object,
            Object,
            bool,
            u16,
        ) -> Object = std::mem::transmute(objc_msgSend as *const ());
        let chars = string(
            objc_getClass(c"NSString".as_ptr()),
            sel_registerName(c"stringWithUTF8String:".as_ptr()),
            chars.as_ptr(),
        );
        let number = get_number(window, sel_registerName(c"windowNumber".as_ptr()));
        let event = make(objc_getClass(c"NSEvent".as_ptr()), sel_registerName(c"keyEventWithType:location:modifierFlags:timestamp:windowNumber:context:characters:charactersIgnoringModifiers:isARepeat:keyCode:".as_ptr()),
            11, Point { x: 0., y: 0. }, modifier_flags(mods), 0., number, std::ptr::null_mut(), chars, chars, false, code);
        anyhow::ensure!(!event.is_null(), "cannot create proof key release");
        send(view, sel_registerName(c"keyUp:".as_ptr()), event);
    }
    Ok(())
}

/// Call GPUI's content-view handlers without passing through NSApplication's
/// event queue or NSWindow's activation and hit-testing logic.
pub fn pointer(
    kind: &str,
    x: f64,
    y: f64,
    mods: gpui::Modifiers,
    clicks: isize,
    delta: i32,
) -> anyhow::Result<()> {
    let (event_type, handler) = match kind {
        "down" => (1, c"mouseDown:"),
        "up" => (2, c"mouseUp:"),
        "right-down" => (3, c"rightMouseDown:"),
        "right-up" => (4, c"rightMouseUp:"),
        "move" => (5, c"mouseMoved:"),
        "drag" => (6, c"mouseDragged:"),
        "scroll" => (22, c"scrollWheel:"),
        _ => anyhow::bail!("unknown pointer event"),
    };
    let flags = modifier_flags(mods);
    unsafe {
        let window = main_window();
        anyhow::ensure!(!window.is_null(), "no proof window");
        let get_number: unsafe extern "C" fn(Object, Selector) -> isize =
            std::mem::transmute(objc_msgSend as *const ());
        let send: unsafe extern "C" fn(Object, Selector, Object) =
            std::mem::transmute(objc_msgSend as *const ());
        let view = editor_view(window);
        anyhow::ensure!(!view.is_null(), "no proof view");
        let class = objc_getClass(c"NSEvent".as_ptr());
        let location = Point { x, y };
        let event = if matches!(kind, "scroll" | "right-down" | "right-up") {
            let cg = if kind == "scroll" {
                CGEventCreateScrollWheelEvent2(std::ptr::null_mut(), 0, 1, delta, 0, 0)
            } else {
                // NSEvent's mouse initializer reports button zero even for right-down.
                CGEventCreateMouseEvent(std::ptr::null_mut(), event_type as u32, location, 1)
            };
            anyhow::ensure!(!cg.is_null(), "cannot create proof {kind} event");
            // An event with no destination window reports a screen-space point.
            // Supply the equivalent quartz point for the view's local point.
            let screen_height = CGDisplayBounds(CGMainDisplayID()).size.y;
            CGEventSetLocation(
                cg,
                Point {
                    x,
                    y: screen_height - y,
                },
            );
            CGEventSetFlags(cg, flags);
            let from_cg: unsafe extern "C" fn(Object, Selector, Object) -> Object =
                std::mem::transmute(objc_msgSend as *const ());
            let event = from_cg(class, sel_registerName(c"eventWithCGEvent:".as_ptr()), cg);
            CFRelease(cg);
            event
        } else {
            let mouse: unsafe extern "C" fn(
                Object,
                Selector,
                usize,
                Point,
                u64,
                f64,
                isize,
                Object,
                isize,
                isize,
                f32,
            ) -> Object = std::mem::transmute(objc_msgSend as *const ());
            let number = get_number(window, sel_registerName(c"windowNumber".as_ptr()));
            mouse(class, sel_registerName(c"mouseEventWithType:location:modifierFlags:timestamp:windowNumber:context:eventNumber:clickCount:pressure:".as_ptr()), event_type, location, flags, 0., number, std::ptr::null_mut(), 0, clicks, 0.)
        };
        anyhow::ensure!(!event.is_null(), "cannot create proof pointer event");
        send(view, sel_registerName(handler.as_ptr()), event);
    }
    Ok(())
}

/// GPUI stops its display link when a window is completely covered. Request
/// the same frame through its AppKit layer delegate so window-id captures do
/// not show stale pixels. Call this outside of a GPUI app update.
pub fn draw_if_occluded() {
    unsafe {
        let window = main_window();
        let state: unsafe extern "C" fn(Object, Selector) -> usize =
            std::mem::transmute(objc_msgSend as *const ());
        const OCCLUSION_VISIBLE: usize = 1 << 1;
        if window.is_null()
            || state(window, sel_registerName(c"occlusionState".as_ptr())) & OCCLUSION_VISIBLE != 0
        {
            return;
        }
        let get: unsafe extern "C" fn(Object, Selector) -> Object =
            std::mem::transmute(objc_msgSend as *const ());
        let view = editor_view(window);
        let layer = get(view, sel_registerName(c"layer".as_ptr()));
        if !layer.is_null() {
            let display: unsafe extern "C" fn(Object, Selector, Object) =
                std::mem::transmute(objc_msgSend as *const ());
            display(view, sel_registerName(c"displayLayer:".as_ptr()), layer);
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn proof_windows_sit_below_the_desktop_picture() {
        // kCGDesktopWindowLevel is far below every normal window level.
        assert_eq!(super::below_desktop_level(), i32::MIN as isize + 24);
        assert!(super::below_desktop_level() < 0);
    }
}

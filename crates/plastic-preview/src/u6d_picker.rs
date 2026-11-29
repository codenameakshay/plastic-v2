#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Format {
    #[default]
    Hex,
    Rgb,
    Rgba,
    Hsl,
}

impl Format {
    pub const ALL: [Self; 4] = [Self::Hex, Self::Rgb, Self::Rgba, Self::Hsl];

    pub fn label(self) -> &'static str {
        match self { Self::Hex => "HEX", Self::Rgb => "RGB", Self::Rgba => "RGBA", Self::Hsl => "HSL" }
    }

    pub fn parse(self, input: &str, inherited_alpha: u8) -> Option<Color> {
        let input = input.trim();
        if self == Self::Hex { return Color::from_hex(input); }
        let label = self.label();
        let input = input.get(..label.len()).filter(|prefix| prefix.eq_ignore_ascii_case(label))
            .and_then(|_| input[label.len()..].strip_prefix('('))
            .and_then(|s| s.strip_suffix(')')).unwrap_or(input);
        let mut fields = input.split(',').map(str::trim);
        let a = fields.next()?;
        let b = fields.next()?;
        let c = fields.next()?;
        let range = |text: &str, max: f32| {
            let n = text.parse::<f32>().ok()?;
            (0. ..=max).contains(&n).then_some(n)
        };
        let parsed = if self == Self::Hsl {
            Color::from_hsl(range(a, 360.)?, range(b.strip_suffix('%')?, 100.)? / 100.,
                range(c.strip_suffix('%')?, 100.)? / 100., inherited_alpha)
        } else {
            let channel = |text| Some(range(text, 255.)?.round() as u8);
            let alpha = if self == Self::Rgba { byte(range(fields.next()?, 1.)?) } else { inherited_alpha };
            Color([channel(a)?, channel(b)?, channel(c)?, alpha])
        };
        fields.next().is_none().then_some(parsed)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Color(pub [u8; 4]);

pub(crate) const SWATCHES: [(&str, Color); 8] = [
    ("White", Color([255, 255, 255, 255])), ("Black", Color([0, 0, 0, 255])),
    ("Yellow", Color([255, 234, 128, 255])), ("Red", Color([251, 113, 133, 255])),
    ("Violet", Color([167, 139, 250, 255])), ("Blue", Color([96, 165, 250, 255])),
    ("Teal", Color([45, 212, 191, 255])), ("Green", Color([134, 239, 172, 255])),
];

impl Color {
    pub fn from_hex(input: &str) -> Option<Self> {
        let hex = input.strip_prefix('#')?;
        if !hex.bytes().all(|b| b.is_ascii_hexdigit()) { return None; }
        let digits = match hex.len() { 3 | 4 => 1, 6 | 8 => 2, _ => return None };
        let channel = |i: usize| u8::from_str_radix(&hex[i * digits..(i + 1) * digits], 16).ok()
            .map(|v| if digits == 1 { v * 17 } else { v });
        let alpha = if hex.len() == 4 * digits { channel(3)? } else { 255 };
        Some(Self([channel(0)?, channel(1)?, channel(2)?, alpha]))
    }

    pub fn hex(self) -> String {
        let Self([r, g, b, a]) = self;
        if a == 255 { format!("#{r:02X}{g:02X}{b:02X}") } else { format!("#{r:02X}{g:02X}{b:02X}{a:02X}") }
    }

    pub fn format(self, format: Format) -> String {
        let Self([r, g, b, a]) = self;
        match format {
            Format::Hex => self.hex(),
            Format::Rgb => format!("rgb({r}, {g}, {b})"),
            Format::Rgba => format!("rgba({r}, {g}, {b}, {:.3})", f32::from(a) / 255.),
            Format::Hsl => {
                let (h, s, l) = self.hsl();
                format!("hsl({h:.2}, {:.2}%, {:.2}%)", s * 100., l * 100.)
            }
        }
    }

    pub fn hsl(self) -> (f32, f32, f32) {
        let [r, g, b, _] = self.0.map(|v| f32::from(v) / 255.);
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let d = max - min;
        let l = (max + min) / 2.;
        if d == 0. { return (0., 0., l); }
        let sector = if max == r { (g - b) / d } else if max == g { (b - r) / d + 2. } else { (r - g) / d + 4. };
        ((sector * 60.).rem_euclid(360.), d / (1. - (2. * l - 1.).abs()), l)
    }

    pub fn from_hsl(h: f32, s: f32, l: f32, a: u8) -> Self {
        let c = (1. - (2. * l - 1.).abs()) * s;
        let h = h.rem_euclid(360.) / 60.;
        let x = c * (1. - (h % 2. - 1.).abs());
        let (r, g, b) = match h as u8 {
            0 => (c, x, 0.), 1 => (x, c, 0.), 2 => (0., c, x),
            3 => (0., x, c), 4 => (x, 0., c), _ => (c, 0., x),
        };
        let m = l - c / 2.;
        Self([byte(r + m), byte(g + m), byte(b + m), a])
    }
}

fn byte(component: f32) -> u8 { (component.clamp(0., 1.) * 255.).round() as u8 }

pub(crate) fn style_color_patch(path: &[&str], text: &str) -> Option<serde_json::Value> {
    let text = text.trim();
    let color = if text.is_empty() && !matches!(path, ["style", "highlight" | "color"]) {
        None
    } else {
        Some(Color::from_hex(text)?)
    };
    if path == ["style", "overrides", "background_color"] {
        let rgb = color.map(|Color([r, g, b, _])| Color([r, g, b, 255]).hex());
        let opacity = color.map(|color| f32::from(color.0[3]) / 255.);
        Some(serde_json::json!({"style":{"overrides":{"background_color":rgb,"background_opacity":opacity}}}))
    } else {
        let value = serde_json::json!(color.map(Color::hex));
        Some(path.iter().rev().fold(value, |value, key| serde_json::json!({*key: value})))
    }
}

pub(crate) fn request_sample<T>(window_active: bool, background: bool, request: impl FnOnce() -> Option<T>) -> Option<T> {
    if window_active && !background { request() } else { None }
}

#[cfg(target_os = "macos")]
pub(crate) mod mac {
    use super::{Color, byte};
    use std::{cell::RefCell, ffi::{c_char, c_int, c_void}, sync::mpsc::{self, Receiver, Sender}};

    type Object = *mut c_void;
    type Selector = *const c_void;
    type Sample = Sender<Option<Color>>;

    thread_local! { static PENDING: RefCell<Option<Sample>> = const { RefCell::new(None) }; }

    #[link(name = "objc")]
    unsafe extern "C" {
        fn objc_getClass(name: *const c_char) -> Object;
        fn sel_registerName(name: *const c_char) -> Selector;
        fn objc_msgSend();
        static _NSConcreteGlobalBlock: u8;
    }

    #[repr(C)]
    struct BlockDescriptor { reserved: usize, size: usize }

    #[repr(C)]
    struct Block {
        isa: &'static u8,
        flags: c_int,
        reserved: c_int,
        invoke: extern "C" fn(&Block, Object),
        descriptor: &'static BlockDescriptor,
    }

    // Apple Blocks ABI: a global, non-capturing block does not need copy/dispose helpers.
    static DESCRIPTOR: BlockDescriptor = BlockDescriptor { reserved: 0, size: size_of::<Block>() };
    static CALLBACK: Block = Block {
        // SAFETY: libSystem exports the Objective-C global block class for the process lifetime.
        isa: unsafe { &_NSConcreteGlobalBlock }, flags: 1 << 28, reserved: 0,
        invoke: complete, descriptor: &DESCRIPTOR,
    };

    extern "C" fn complete(_: &Block, color: Object) {
        let color = if color.is_null() { None } else {
            // SAFETY: the AppKit handler receives a live NSColor. Convert it to sRGB before reading channels.
            unsafe {
                let object: unsafe extern "C" fn(Object, Selector) -> Object = std::mem::transmute(objc_msgSend as *const ());
                let convert: unsafe extern "C" fn(Object, Selector, Object) -> Object = std::mem::transmute(objc_msgSend as *const ());
                let component: unsafe extern "C" fn(Object, Selector) -> f64 = std::mem::transmute(objc_msgSend as *const ());
                let space = object(objc_getClass(c"NSColorSpace".as_ptr()), sel_registerName(c"sRGBColorSpace".as_ptr()));
                let srgb = convert(color, sel_registerName(c"colorUsingColorSpace:".as_ptr()), space);
                (!srgb.is_null()).then(|| Color([c"redComponent", c"greenComponent", c"blueComponent", c"alphaComponent"]
                    .map(|name| byte(component(srgb, sel_registerName(name.as_ptr())) as f32))))
            }
        };
        if let Some(tx) = PENDING.take() {
            let _ = tx.send(color);
        }
    }

    // Called only from a GPUI click on the main thread. AppKit retains the sampler until completion.
    pub(super) fn start() -> Option<Receiver<Option<Color>>> {
        if PENDING.with_borrow(Option::is_some) { return None; }
        // SAFETY: selectors and message signatures match AppKit and NSObject. The block is static.
        unsafe {
            let object: unsafe extern "C" fn(Object, Selector) -> Object = std::mem::transmute(objc_msgSend as *const ());
            let release: unsafe extern "C" fn(Object, Selector) = std::mem::transmute(objc_msgSend as *const ());
            let show: unsafe extern "C" fn(Object, Selector, &Block) = std::mem::transmute(objc_msgSend as *const ());
            let sampler = object(objc_getClass(c"NSColorSampler".as_ptr()), sel_registerName(c"new".as_ptr()));
            if sampler.is_null() { return None; }
            let (tx, rx) = mpsc::channel();
            PENDING.set(Some(tx));
            show(sampler, sel_registerName(c"showSamplerWithSelectionHandler:".as_ptr()), &CALLBACK);
            release(sampler, sel_registerName(c"release".as_ptr()));
            Some(rx)
        }
    }
}

pub(crate) fn sample_screen(active: bool, background: bool) -> Option<std::sync::mpsc::Receiver<Option<Color>>> {
    request_sample(active, background, || {
        #[cfg(target_os = "macos")]
        { mac::start() }
        #[cfg(not(target_os = "macos"))]
        { None }
    })
}

#[test]
fn u6d_color_picker_preserves_channels_and_gates_native_requests() {
    let color = Format::Rgba.parse("rgba(255, 0, 128, 0.25)", 255).unwrap();
    assert_eq!(color.hex(), "#FF008040");
    for mode in Format::ALL {
        assert_eq!(mode.parse(&color.format(mode), 64), Some(color), "{}", mode.label());
    }
    assert_eq!(Format::Hsl.parse("hsl(120, 100%, 50%)", 255).unwrap().hex(), "#00FF00");
    assert_eq!(Format::Hex.parse("#aB09", 255).unwrap().hex(), "#AABB0099");
    assert_eq!(Format::Rgb.parse("RGB(0, 255, 0)", 255).unwrap().hex(), "#00FF00");
    assert_eq!(Format::Rgb.parse("rgb(256,0,0)", 255), None);
    assert_eq!(Format::Hex.parse("#Fπ900", 255), None);
    let patch = style_color_patch(&["style", "overrides", "background_color"], &color.hex()).unwrap();
    let overrides = &patch["style"]["overrides"];
    assert_eq!(overrides["background_color"], "#FF0080");
    assert!((overrides["background_opacity"].as_f64().unwrap() - 64. / 255.).abs() < 1e-6);
    assert!(style_color_patch(&["style", "color"], "").is_none());
    assert_eq!(style_color_patch(&["style", "highlight"], &color.hex()).unwrap()["style"]["highlight"], "#FF008040");
    let mut requests = 0;
    let mut sampler = || { requests += 1; Some(None::<Color>) };
    assert_eq!(request_sample(false, false, &mut sampler), None);
    assert_eq!(request_sample(true, true, &mut sampler), None);
    assert_eq!(request_sample(true, false, &mut sampler), Some(None));
    assert_eq!(requests, 1);
}

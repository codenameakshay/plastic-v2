use gpui::{
    App, Context, Div, IntoElement, Render, SharedString, Stateful, Window, div, prelude::*, px,
    rgb, Rems, rems,
};
use std::borrow::Cow;

include!(concat!(env!("OUT_DIR"), "/fonts.rs"));

pub const PAGE: u32 = 0x141414;
pub const SURFACE: u32 = 0x202020;
pub const SUNKEN: u32 = 0x161616;
pub const RAISED: u32 = 0x262626;
pub const ELEVATED: u32 = 0x2e2e2e;
pub const DIALOG: u32 = 0x1f1f1f;
pub const BACKGROUND: u32 = 0x1a1a1a;
pub const GUTTER: u32 = 0x000000;
pub const RAIL: u32 = 0x0c0c0c;
pub const VIEWER: u32 = 0x101010;
pub const SEARCH_HINT: u32 = TERTIARY;
pub const HEADER_COLUMN: u32 = 0x1d1d1d;
pub const TRACK_HEADER: u32 = 0x272727;
pub const TRACK: u32 = 0x232323;
pub const TEXT: u32 = 0xf5f5f5;
pub const SECONDARY: u32 = 0xc2c2c2;
pub const TERTIARY: u32 = 0xababab;
pub const DISABLED: u32 = 0x737373;
pub const ACCENT: u32 = 0x404040;
pub const INTERACTION: u32 = 0x85b2f9;
pub const RING: u32 = INTERACTION;
pub const PRIMARY_BUTTON: u32 = INTERACTION;
pub const PRIMARY_HOVER: u32 = 0xa4c6ff;
pub const PRIMARY_INK: u32 = 0x101821;
pub const INTERACTION_TINT: u32 = 0x23344e;
pub const ERROR: u32 = 0xe37878;
pub const ERROR_TINT: u32 = 0x42282b;
pub const WHITE: u32 = 0xffffff;
pub const SELECTION: u32 = INTERACTION;
pub const MEDIA_EDGE: u32 = 0xffffff1a;
pub const VIEWER_EDGE: u32 = 0xffffff44;
pub const TRIM_HANDLE_W: f32 = 8.;
pub const WAVEFORM: u32 = 0x3cdda7;
pub const WAVEFORM_SHADOW: u32 = 0x30765f;
pub const WARNING: u32 = 0xfbbd23;
pub const CONFLICT: u32 = 0x48262c;
pub const LINT_REFUSAL: u32 = 0x3d2e12;
pub const VIDEO: u32 = 0x2680d9;
pub const AUDIO: u32 = 0x1c7054;
pub const IMAGE: u32 = 0xa347d1;
pub const TITLE: u32 = 0x834052;
pub const CAPTION: u32 = 0x5d4db3;
pub const CODE: u32 = 0xb5405f;
pub const ADJUSTMENT: u32 = 0xaa5909;
pub const ZOOM: u32 = 0x2258c3;

pub const BORDER: u32 = 0xffffff0f;
pub const BORDER_STRONG: u32 = 0xffffff29;
pub const FIELD_EDGE: u32 = 0x707070;
pub const ERROR_EDGE: u32 = 0x804e50;
pub const BADGE: u32 = 0x0c0c0cc7;
pub const CLIP_LABEL: u32 = 0x111111b3;
pub const CLEAR: u32 = 0x00000000;
pub const TEXT_SELECTION: u32 = 0x85b2f966;

pub const XS: f32 = 4.;
pub const SM: f32 = 6.;
pub const MD: f32 = 8.;
pub const LG: f32 = 12.;
pub const XL: f32 = 16.;
pub const PAGE_PAD: f32 = 24.;
pub const PAGE_MAX: f32 = 880.;
pub const SETTINGS_MAX: f32 = 832.;
pub const PANEL_RADIUS: f32 = 10.;
pub const CONTROL_RADIUS: f32 = 8.;
pub const PROSE_MAX: f32 = 425.;
pub const STATE_ICON: f32 = 20.;
pub const STATE_DISC: f32 = 36.;
pub const FOCUS_WIDTH: f32 = 2.;
pub const META: f32 = 12.;
pub const SECTION: f32 = 11.;
pub const TIME_W: f32 = 88.;
pub const MENU_W: f32 = 220.;
pub const MENU_ROW: f32 = 28.;
pub const META_LINE: f32 = 16.;
pub const BADGE_TEXT: f32 = 11.;
pub const UI: f32 = 12.;
pub const BODY: f32 = 13.;
pub const BODY_LINE: f32 = 19.;
pub const PANEL_TITLE: f32 = 13.;
pub const PAGE_TITLE: f32 = 24.;
pub const PAGE_TITLE_LINE: f32 = 32.;
pub const VALUE_W: f32 = 80.;
pub const TITLE_H: f32 = 38.;
pub const TOOLBAR_H: f32 = 36.;
pub const RAIL_W: f32 = 36.;
pub const LIBRARY_W: f32 = 224.;
pub const INSPECTOR_W: f32 = 256.;
pub const LABEL_W: f32 = 248.;
pub const RULER_H: f32 = 29.;
pub const CONTROL_TARGET: f32 = 28.;
pub const TRACK_TARGET: f32 = 28.;
pub const ROW_H: f32 = 29.;
pub const STANDARD_ROW_H: f32 = 34.;
pub const VIDEO_ROW_H: f32 = 50.;
pub const AUDIO_ROW_H: f32 = 42.;
pub const AUDIO_LABEL_H: f32 = 16.;
pub const AUDIO_LABEL_BG: u32 = 0x174a3b;
pub const TIMELINE_HANDLE_H: f32 = 8.;
pub const VIEWER_INSET: f32 = 12.;

/// Express a fixed UI measurement as a rem while preserving its point size at
/// actual-size zoom (GPUI's default 16-point base em).
/// Keep media, canvas, timeline-time and pointer-coordinate geometry in `px`.
pub fn ui(value: f32) -> Rems {
    rems(value / 16.)
}

#[derive(Clone)]
pub struct Fonts {
    pub ui: SharedString,
    pub mono: SharedString,
}

impl Fonts {
    pub fn load(cx: &App) -> Self {
        let text = cx.text_system();
        for &font in GEIST_FONTS {
            let _ = text.add_fonts(vec![Cow::Borrowed(font)]);
        }
        Self::from_names(&text.all_font_names())
    }

    fn from_names(names: &[String]) -> Self {
        let family = |name: &'static str, fallback: &'static str| {
            if names.iter().any(|font| font == name) {
                name
            } else {
                fallback
            }
            .into()
        };
        Self {
            ui: family("Geist", ".SystemUIFont"),
            mono: family("Geist Mono", "Menlo"),
        }
    }
}

pub fn keyboard_button(button: Stateful<Div>) -> Stateful<Div> {
    button.tab_index(0).border_1().border_color(gpui::rgba(CLEAR))
        .focus(focus_ring)
}

pub fn focus_ring<S: Styled>(style: S) -> S {
    style.shadow(vec![gpui::BoxShadow {
        color: rgb(RING).into(),
        offset: Default::default(),
        blur_radius: px(0.),
        spread_radius: px(FOCUS_WIDTH),
    }])
}

pub fn fit_label(text: &str, width: f32, font: &SharedString, cx: &App) -> SharedString {
    if width < META {
        return SharedString::default();
    }
    let font = gpui::font(font.clone());
    let mut runs = vec![gpui::TextRun {
        len: text.len(),
        font: font.clone(),
        color: rgb(TEXT).into(),
        background_color: None,
        underline: None,
        strikethrough: None,
    }];
    cx.text_system().line_wrapper(font, px(META)).truncate_line(
        text.to_owned().into(),
        px(width),
        "…",
        &mut runs,
    )
}

pub fn fit_words(text: &str, width: f32, font: &SharedString, cx: &App) -> SharedString {
    let fitted = fit_label(text, width, font, cx);
    whole_words(text, fitted)
}

fn whole_words(text: &str, fitted: SharedString) -> SharedString {
    let Some(prefix) = fitted.strip_suffix('…').filter(|_| fitted.as_ref() != text) else {
        return fitted;
    };
    let boundary = if text.strip_prefix(prefix).is_some_and(|suffix| suffix.starts_with(char::is_whitespace)) {
        prefix.trim_end()
    } else {
        prefix.rsplit_once(char::is_whitespace).map_or("", |(before, _)| before.trim_end())
    };
    format!("{boundary}…").into()
}

struct Tip(SharedString, Option<crate::chrome::Measured>);

impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().relative()
            .max_w(px(340.))
            .px(px(MD))
            .py(px(XS))
            .rounded(px(SM))
            .bg(rgb(ELEVATED))
            .text_color(rgb(TEXT))
            .text_size(px(META))
            .when_some(self.1.as_ref(), |el, measured| {
                el.child(measured.mark(format!("tooltip:{}", self.0)))
            })
            .child(self.0.clone())
    }
}

pub fn tip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> gpui::AnyView {
    let text = text.into();
    move |_, cx| cx.new(|_| Tip(text.clone(), None)).into()
}

pub fn icon_button(
    id: impl Into<gpui::ElementId>,
    icon: crate::icons::Icon,
    label: &str,
    on: bool,
) -> Stateful<Div> {
    keyboard_button(icon_control(id, icon, on)).tooltip(tip(label.to_owned()))
}

pub fn icon_control(id: impl Into<gpui::ElementId>, icon: crate::icons::Icon, on: bool) -> Stateful<Div> {
    let color = if on { rgb(TEXT) } else { rgb(SECONDARY) };
    div()
        .id(id)
        .flex_none()
        .size(ui(CONTROL_TARGET))
        .flex()
        .items_center()
        .justify_center()
        .rounded(ui(SM))
        .bg(if on {
            rgb(ACCENT)
        } else {
            gpui::rgba(CLEAR)
        })
        .hover(|s| s.bg(rgb(RAISED)))
        .active(|s| s.bg(rgb(ACCENT)))
        .cursor_pointer()
        .child(icon.draw(color, 14.))
}

pub fn measured_tip(text: &str, measured: &crate::chrome::Measured) -> impl Fn(&mut Window, &mut App) -> gpui::AnyView + 'static {
    let text = SharedString::from(text.to_owned());
    let measured = measured.clone();
    move |_, cx| cx.new(|_| Tip(text.clone(), Some(measured.clone()))).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caption_truncation_uses_whole_words() {
        for (text, fitted, expected) in [
            ("one two three", "one tw…", "one…"),
            ("one two three", "one two…", "one two…"),
            ("one two three", "on…", "…"),
            ("café crème brûlée", "café crè…", "café…"),
            ("one\ntwo", "one…", "one…"),
            ("Already complete…", "Already complete…", "Already complete…"),
        ] {
            assert_eq!(whole_words(text, fitted.into()).as_ref(), expected);
        }
    }

    fn channel(color: u32, shift: u32) -> f64 {
        f64::from((color >> shift) & 255) / 255.
    }

    fn luminance(color: u32) -> f64 {
        [(16, 0.2126), (8, 0.7152), (0, 0.0722)].into_iter().map(|(shift, weight)| {
            let value = channel(color, shift);
            weight * if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
        }).sum()
    }

    fn contrast(a: u32, b: u32) -> f64 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn small_text_and_focus_ring_have_contrast() {
        for surface in [PAGE, SURFACE, RAISED, ELEVATED, TRACK_HEADER, DIALOG] {
            assert!(contrast(SEARCH_HINT, surface) >= 4.5, "hint on {surface:06x}");
            assert!(contrast(SECONDARY, surface) >= 4.5, "secondary on {surface:06x}");
        }
        assert!(contrast(PRIMARY_INK, PRIMARY_BUTTON) >= 4.5);
        assert!(contrast(PRIMARY_INK, PRIMARY_HOVER) >= 4.5);
        assert!(contrast(ERROR, ERROR_TINT) >= 4.5);
        assert!(contrast(RING, RAISED) >= 3.);
        assert!(contrast(RING, RAIL) >= 3.);
        for surface in [SUNKEN, SURFACE, RAISED] {
            assert!(contrast(FIELD_EDGE, surface) >= 3., "field edge on {surface:06x}");
        }
        assert!(contrast(WHITE, TITLE) >= 4.5);
        assert!(contrast(TERTIARY, TRACK) >= 4.5);

        let project = crate::tests::project();
        let content = &project.tracks[0].items[0].content;
        let fill = crate::timeline::color(content);
        let under_label = crate::timeline_ui::clip_label_scrim(content).map_or(fill, |scrim| {
            let alpha = channel(scrim, 0);
            [16, 8, 0].into_iter().fold(0, |color, shift| {
                let value = channel(scrim >> 8, shift) * alpha + channel(fill, shift) * (1. - alpha);
                color | (((value * 255.).round() as u32) << shift)
            })
        });
        assert!(contrast(WHITE, under_label) >= 4.5);
    }

    #[test]
    fn an_unavailable_geist_family_uses_the_platform_fallback() {
        let fonts = Fonts::from_names(&[]);
        assert_eq!(fonts.ui.as_ref(), ".SystemUIFont");
        assert_eq!(fonts.mono.as_ref(), "Menlo");
        let fonts = Fonts::from_names(&["Geist Mono".into()]);
        assert_eq!(fonts.ui.as_ref(), ".SystemUIFont");
        assert_eq!(fonts.mono.as_ref(), "Geist Mono");
    }
}

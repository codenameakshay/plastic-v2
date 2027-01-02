use crate::{chat, chrome::{self, text_button}, editing, icons::Icon, theme as t};
use anyhow::{Context as _, Result, ensure};
use gpui::{AnyElement, Bounds, Context, FocusHandle, MouseButton, Pixels, Render, Task, Window,
    div, img, prelude::*, px, rgb};
use serde_json::Value;
use std::{cell::Cell, path::{Path, PathBuf}, process::{Command, Stdio}, rc::Rc, sync::OnceLock};

#[path = "recipe_preview.rs"]
mod recipe_preview;
#[path = "design_capture_recipes.rs"]
pub(crate) mod design_capture;
use recipe_preview::{Action, Clip, PICTURE_HEIGHT, Player};

const CATALOG: &str = include_str!("../../../recipes/catalog.json");
const CATALOG_END_PAD: f32 = 140.;

fn last_recipe_offset(max_scroll: Pixels) -> Pixels {
    (max_scroll - px(CATALOG_END_PAD)).max(px(0.))
}

fn recipes_below_fold(max_scroll: Pixels, offset: Pixels) -> bool {
    last_recipe_offset(max_scroll) + offset > px(2.)
}

#[test]
fn recipes_scroll_cue_counts_cards_not_bottom_padding() {
    assert!(!recipes_below_fold(px(100.), px(0.)));
    assert!(!recipes_below_fold(px(140.), px(0.)));
    assert!(recipes_below_fold(px(220.), px(0.)));
    assert!(recipes_below_fold(px(220.), px(-60.)));
    assert!(!recipes_below_fold(px(220.), px(-80.)));
    assert!(!recipes_below_fold(px(220.), px(-220.)));
}

pub(crate) fn catalog() -> &'static [Value] {
    static CATALOG_ROWS: OnceLock<Vec<Value>> = OnceLock::new();
    CATALOG_ROWS.get_or_init(|| serde_json::from_str(CATALOG).expect("bundled recipe catalog"))
}

pub(crate) fn field<'a>(recipe: &'a Value, key: &str) -> &'a str {
    recipe[key].as_str().expect("bundled recipe string")
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Kind {
    #[default]
    All,
    Edit,
    Grade,
    Scene,
}

impl Kind {
    const OPTIONS: [(Self, &'static str); 4] = [
        (Self::All, "All"), (Self::Edit, "Edits"), (Self::Grade, "Grades"), (Self::Scene, "Scenes"),
    ];

    pub(crate) fn of(id: &str) -> Self {
        match id.split_once('.').map(|(kind, _)| kind) {
            Some("grade") => Self::Grade,
            Some("scene") => Self::Scene,
            _ => Self::Edit,
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self { Self::Grade => "Color grade", Self::Scene => "Scene", _ => "Edit template" }
    }

    pub(crate) fn group(self) -> &'static str {
        match self { Self::Grade => "Color grades", Self::Scene => "Scenes", _ => "Edit templates" }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum FormatFilter {
    #[default]
    Any,
    Fixed,
    Flexible,
}

impl FormatFilter {
    const OPTIONS: [Self; 3] = [Self::Any, Self::Fixed, Self::Flexible];

    pub(crate) fn accepts(self, recipe: &Value) -> bool {
        let fixed = field(recipe, "id") == "match-cut-sfx-edit";
        match self { Self::Any => true, Self::Fixed => fixed, Self::Flexible => !fixed }
    }

    fn label(self, filter: FormatAxis) -> &'static str {
        match (self, filter) {
            (Self::Any, FormatAxis::Length) => "Any length",
            (Self::Any, FormatAxis::Aspect) => "Any aspect",
            (Self::Fixed, FormatAxis::Length) => "18.4 seconds",
            (Self::Fixed, FormatAxis::Aspect) => "4:3",
            (Self::Flexible, _) => "Flexible",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FormatAxis { Length, Aspect }

impl FormatAxis {
    fn label(self) -> &'static str {
        match self { Self::Length => "Length", Self::Aspect => "Aspect" }
    }
}

pub(crate) fn palette(id: &str) -> [u32; 4] {
    match id {
        "grade.black-and-white" => [0x141619, 0x5d6063, 0xbfc1bf, 0xe9e8df],
        "grade.bleach-bypass" => [0x252429, 0x615e59, 0xaaa58c, 0xe5dbbc],
        "grade.brighter-darker" => [0x242d37, 0x405468, 0x83b6cb, 0xf2dcab],
        "grade.cooler" => [0x152337, 0x345979, 0x7ba7b7, 0xd8dede],
        "grade.day-for-night" => [0x0b1229, 0x22386b, 0x5277a5, 0x8cafd8],
        "grade.film" => [0x373a35, 0x666b56, 0xbca581, 0xe7d1a6],
        "grade.golden-hour" => [0x3b2735, 0x9b5844, 0xe6a55e, 0xffda8d],
        "grade.moody" => [0x171c2a, 0x333843, 0x687079, 0x8d897c],
        "grade.more-contrast" => [0x0d1318, 0x234053, 0xd7a76e, 0xffeaca],
        "grade.more-vivid-muted" => [0x152e49, 0x347a97, 0xe56b45, 0xf8ca4e],
        "grade.softer-faded" => [0x4c535b, 0x82898c, 0xad9a93, 0xe2cec1],
        "grade.teal-and-orange" => [0x12323c, 0x327d82, 0xe28a5e, 0xffc995],
        "grade.warmer" => [0x3b2730, 0x885244, 0xc88b67, 0xeac5a3],
        "reel.creator-tutorial" => [0x0d0d0f, 0x2a2e12, 0xdcf55e, 0xe8a0e8],
        "reel.lyric-collage" => [0x7a1f22, 0xa32e2f, 0xefeae5, 0xd8c7a6],
        "reel.founder-story" => [0x1d1d1d, 0x646800, 0xf9fc8e, 0xfcfc54],
        "reel.retro-explainer" => [0x2b303b, 0xe3262b, 0xe7dcc2, 0x38e84a],
        "reel.recreate-reference" => [0x1a1a1f, 0x5a5f6b, 0xd9d9d9, 0xff3cc8],
        "reel.app-journey" => [0xf4f4f5, 0xe5202b, 0x549ef8, 0x1c1c1e],
        "reel.motion-design" => [0x0e0d10, 0xfe4a1d, 0x1b35f5, 0xffc928],
        "reel.visual-essay" => [0x151216, 0xe02712, 0xf08a24, 0xd9d6da],
        "launch.story-film" => [0x0b0b0f, 0x318fdd, 0xfdb064, 0xf9ec06],
        "launch.centered-mark" => [0x0a0a0c, 0x0f52c7, 0xf5f5f7, 0xff2d55],
        "launch.dark-orbit" => [0x050607, 0x0b3d22, 0x1cf572, 0xf4f4f5],
        "launch.shape-cuts" => [0x050507, 0xd9622b, 0x4c6273, 0xeceae2],
        "reel.story-trailer" => [0x0a1316, 0xa21b19, 0xc6ba9c, 0xeae4cf],
        "reel.field-notes" => [0xfbf8f5, 0x284b9a, 0xb85a28, 0x141d2e],
        "launch.product-orbit" => [0xf6f6f6, 0xe86b58, 0xe09f1f, 0xcfd4de],
        "launch.archive-film" => [0x010101, 0x112eb8, 0x5be0d4, 0xff5c39],
        "reel.big-type" => [0x000000, 0xf15e07, 0x5a5a5a, 0xf2f2f2],
        "reel.lyric-stage" => [0x1b1430, 0xff5eb8, 0xffd684, 0xeef4fc],
        "launch.name-parade" => [0x000000, 0xf81420, 0xf8e800, 0xf5f5f5],
        "launch.chat-story" => [0xffffff, 0x0f52c7, 0xf1f2f6, 0x14161b],
        "launch.living-catalogue" => [0xe9e4d8, 0xee310a, 0xe3c3cc, 0x073f2a],
        "launch.status-morph" => [0x000000, 0xff4b6e, 0x3f7bff, 0xf5f7fa],
        "reel.typed-story" => [0xe4e9f0, 0x2b5b84, 0xf3dfb8, 0x14161b],
        "launch.lock-screen" => [0x1c0f3f, 0x6d4aff, 0xff69a8, 0xf5f3ff],
        "launch.floating-screens" => [0x2f4a2c, 0xf1e3c0, 0x4a90e2, 0x101214],
        "reel.nature-documentary" => [0x14302c, 0x5f8a7c, 0xc9d8c8, 0xf3f0e6],
        "reel.fair-share" => [0x14110e, 0xc9963f, 0x3b57c4, 0xf4efe6],
        "reel.two-lives" => [0xd98a3a, 0x3f6d8c, 0x0e0f12, 0xf4ede2],
        "reel.endless-zoom" => [0x141d2e, 0xf5b971, 0x4f7f6b, 0xf6f3ec],
        "launch.noise-to-calm" => [0x151515, 0xb3003c, 0xf3c08a, 0xfaf0dc],
        "reel.paper-hands" => [0xb08a5a, 0x3f93b5, 0x2a5fa0, 0xf4f1ea],
        "scene.interior" => [0x322324, 0x62504b, 0xbd8656, 0xeac896],
        "scene.night-city" => [0x151737, 0x343557, 0x56648e, 0xd19976],
        "scene.outdoor-golden-hour" => [0x1d342b, 0x5d6840, 0xc5904e, 0xf9cb83],
        "scene.space" => [0x14142c, 0x43294b, 0x83608c, 0xcbbbdc],
        "scene.studio-product" => [0x22342e, 0x45675a, 0x8fb5a5, 0xd5e0bb],
        _ => [0x222530, 0x3c5468, 0x53958a, 0xc3ab79],
    }
}

fn recipe_thumbnail(id: &str) -> gpui::Div {
    let colors = palette(id);
    let kind = Kind::of(id);
    let strip = match kind {
        Kind::Scene => scene_thumbnail(id, colors),
        Kind::Edit => div().size_full().p(px(t::MD)).bg(rgb(colors[0])).flex().flex_col().gap(px(3.))
            .children([([2., 1., 3.], colors[1]), ([1., 3., 2.], colors[2]), ([3., 2., 1.], colors[3])]
                .map(|(widths, color)| div().flex().flex_1().gap(px(3.))
                    .children(widths.map(|width| div().h_full().w(gpui::relative(width / 6.1))
                        .rounded(px(2.)).bg(rgb(color)))))),
        _ => div().size_full().flex().children(colors.into_iter().map(|color| div().h_full().flex_1().bg(rgb(color)))),
    };
    div().relative().h(px(52.)).w_full().flex_none().overflow_hidden().rounded(px(t::XS))
        .border_1().border_color(gpui::rgba(t::BORDER_STRONG)).child(strip)
        .child(div().absolute().left(px(t::MD)).bottom(px(t::MD))
            .size(px(22.)).bg(gpui::rgba(t::BADGE)).rounded(px(t::XS))
            .flex().items_center().justify_center()
            .child(match kind { Kind::Grade => Icon::Effects, Kind::Scene => Icon::Image, _ => Icon::Split }
                .draw(rgb(t::WHITE), 12.)))
}

fn scene_thumbnail(id: &str, [dark, mid, light, bright]: [u32; 4]) -> gpui::Div {
    let base = div().size_full().relative().bg(rgb(dark));
    let box_at = |left, bottom, w, h, color| div().absolute().left(gpui::relative(left))
        .bottom(px(bottom)).w(px(w)).h(px(h)).bg(rgb(color));
    match id {
        "scene.interior" => base.bg(rgb(light))
            .child(div().absolute().bottom_0().w_full().h(px(15.)).bg(rgb(mid)))
            .child(box_at(0.2, 24., 37., 26., bright).border_2().border_color(rgb(mid)))
            .child(box_at(0.51, 12., 62., 17., dark).rounded(px(3.)))
            .child(box_at(0.62, 9., 58., 7., mid).rounded_full()),
        "scene.night-city" => base.children([24., 39., 29., 44., 21., 33., 27.].into_iter().enumerate()
            .map(|(i, h)| box_at(0.12 + i as f32 * 0.105, 0., 20., h, if i % 2 == 0 { mid } else { light })
                .child(div().absolute().top(px(5.)).left(px(4.)).size(px(3.)).bg(rgb(bright))))),
        "scene.outdoor-golden-hour" => base.bg(rgb(light))
            .child(box_at(0.66, 21., 25., 25., bright).rounded_full())
            .child(div().absolute().bottom_0().w_full().h(px(23.)).bg(rgb(mid)))
            .child(div().absolute().bottom_0().w_full().h(px(12.)).bg(rgb(dark))),
        "scene.space" => base
            .child(box_at(0.62, 7., 43., 43., mid).rounded_full().border_2().border_color(rgb(light)))
            .children([(0.23, 38.), (0.4, 19.), (0.55, 42.), (0.87, 34.), (0.82, 10.)]
                .map(|(left, y)| box_at(left, y, 2., 2., bright).rounded_full())),
        _ => base.bg(rgb(mid))
            .child(box_at(0.37, 3., 84., 9., dark).rounded_full())
            .child(box_at(0.48, 9., 34., 39., light).rounded(px(7.)).border_2().border_color(rgb(bright))),
    }
}

fn matching(query: &str, kind: Kind) -> impl Iterator<Item = &'static Value> {
    let query = query.trim().to_lowercase();
    catalog().iter().filter(move |recipe| {
        let id = field(recipe, "id");
        (kind == Kind::All || kind == Kind::of(id))
            && (id.contains(&query) || field(recipe, "name").to_lowercase().contains(&query))
    })
}

pub(crate) struct Details<'a> {
    pub(crate) instructions: &'a str,
    pub(crate) inputs: Vec<&'a str>,
    pub(crate) files: &'static [&'static str],
}

pub(crate) fn details(recipe: &Value) -> Details<'_> {
    let files: &[_] = match field(recipe, "id") {
        "match-cut-sfx-edit" => &[
            "MATCH-CUT.md", "structure.json", "templates/caption.jsx",
            "shaders/film.glsl", "shaders/shaders.json",
        ],
        "reel.creator-tutorial" => &[
            "STYLE.md", "structure.json", "templates/tv-frame.glsl", "templates/captions.tsx",
            "templates/kinetic.tsx", "templates/app-screen.tsx", "templates/pip-cards.tsx",
        ],
        "reel.lyric-collage" => &[
            "STYLE.md", "structure.json", "templates/background.tsx", "templates/lyrics.tsx",
            "templates/collage.tsx", "templates/paper-note.tsx", "templates/envelope-letter.tsx",
        ],
        "reel.founder-story" => &["STYLE.md", "structure.json", "templates/captions.tsx", "templates/card.tsx"],
        "reel.retro-explainer" => &[
            "STYLE.md", "structure.json", "templates/kinetic-title.tsx", "templates/iris-wipe.tsx",
            "templates/name-card.tsx", "templates/chart-desk.tsx", "templates/typewriter-chart.tsx",
            "templates/word-reveal-card.tsx", "templates/newspaper.tsx", "templates/spotlight-words.tsx",
            "templates/halftone-overlay.tsx",
        ],
        "reel.recreate-reference" => &["PROCESS.md", "shotlist.md", "templates/onion-skin.tsx"],
        "reel.app-journey" => &[
            "STYLE.md", "structure.json", "templates/calendar-lens.tsx", "templates/clip-wall.tsx",
            "templates/lens-warp.glsl", "templates/places-card.tsx", "templates/route-ribbon.tsx",
            "templates/shaders.json", "templates/social-post.tsx",
        ],
        "reel.motion-design" => &[
            "STYLE.md", "structure.json", "templates/bounce-ball.tsx", "templates/halftone-pulse.tsx",
            "templates/hud-overlay.tsx", "templates/rhythm-shapes.tsx", "templates/ribbons.tsx",
            "templates/shape-morph.tsx", "templates/split-cube.tsx", "templates/title-lockup.tsx",
            "templates/toggle-dashboard.tsx", "templates/type-slam.tsx",
        ],
        "reel.visual-essay" => &[
            "STYLE.md", "structure.json", "templates/keyword-card.tsx", "templates/letter-objects.tsx",
            "templates/opening-question.tsx", "templates/pixel-ring.tsx", "templates/scatter-outro.tsx",
            "templates/thermal-subject.tsx",
        ],
        "launch.story-film" => &[
            "STYLE.md", "structure.json", "templates/act1-montage.tsx", "templates/act1-opening.tsx",
            "templates/act2-archive-notifs.tsx", "templates/act2-history-collage.tsx",
            "templates/act2-macro-screen.tsx", "templates/act2-rain-pile.tsx",
            "templates/act3-tasks-glow-ring.tsx", "templates/act3-until-now-logo.tsx",
            "templates/act4-museum-endcard.tsx", "templates/subtitles-overlay.tsx",
        ],
        "launch.centered-mark" => &[
            "STYLE.md", "structure.json", "templates/black-reveal.tsx", "templates/mark-lockup.tsx",
            "templates/marquee-crop.tsx", "templates/pattern-wall.tsx", "templates/phone-profile.tsx",
            "templates/radial-orbit.tsx", "templates/rolling-list.tsx", "templates/stock-stage.tsx",
            "templates/terminal-crt.tsx", "templates/wave-hub.tsx",
        ],
        "launch.dark-orbit" => &[
            "STYLE.md", "structure.json", "templates/mascot-flythrough.tsx", "templates/phone-orbit.tsx",
            "templates/tagline-wordmark.tsx", "templates/tilted-tokens-type.tsx", "templates/token-dial.tsx",
            "templates/xray-chat.tsx", "templates/xray-drop-screen.tsx",
        ],
        "launch.shape-cuts" => &[
            "STYLE.md", "structure.json", "templates/breather-focus.tsx", "templates/horizon-wordmark.tsx",
            "templates/opening-rim.tsx", "templates/shape-cut.tsx",
        ],
        "reel.story-trailer" => &[
            "STYLE.md", "structure.json", "templates/assembled-plate.tsx", "templates/ice-lantern.tsx",
            "templates/lens-eye.tsx", "templates/map-pinboard.tsx", "templates/pinned-letter.tsx",
            "templates/title-stamp.tsx", "templates/window-silhouette.tsx", "templates/woodcut-poster.tsx",
        ],
        "reel.field-notes" => &[
            "STYLE.md", "structure.json", "check-illustration.mjs", "templates/anatomy-plate.tsx",
            "templates/colorblind-lines.tsx", "templates/cycle-dial.tsx", "templates/dot-zoom-pie.tsx",
            "templates/end-card.tsx", "templates/journal-plates.tsx", "templates/opening-plate.tsx",
            "templates/plate-wall.tsx", "templates/scatter-build.tsx", "templates/trend-regroup.tsx",
        ],
        "launch.product-orbit" => &[
            "STYLE.md", "structure.json", "templates/callout-lineup.tsx", "templates/calm-endmark.tsx",
            "templates/colour-flower.tsx", "templates/exploded-core.tsx", "templates/macro-orbit.tsx",
            "templates/pinwheel-battery.tsx", "templates/signal-pulse.tsx",
        ],
        "launch.archive-film" => &[
            "STYLE.md", "structure.json", "templates/archive-montage.tsx", "templates/earth-endcard.tsx",
            "templates/neon-diagram.tsx", "templates/route-map.tsx", "templates/square-window.tsx",
        ],
        "reel.big-type" => &[
            "STYLE.md", "structure.json", "templates/behind-type.tsx", "templates/bw-grain.glsl",
            "templates/mark-stop.tsx", "templates/shaders.json", "templates/strobe-drop.tsx",
        ],
        "reel.lyric-stage" => &[
            "STYLE.md", "structure.json", "templates/brush-behind.tsx", "templates/chrome-headlights.tsx",
            "templates/cinema-board.tsx", "templates/drop-banners.tsx", "templates/garage-tags.tsx",
            "templates/moon-condensed.tsx", "templates/puffy-stickers.tsx", "templates/ransom-title.tsx",
        ],
        "launch.name-parade" => &[
            "STYLE.md", "structure.json", "templates/final-mark.tsx", "templates/macro-crops.tsx",
            "templates/mark-parade.tsx", "templates/mark-wall.tsx", "templates/step-zoom.tsx",
        ],
        "launch.chat-story" => &[
            "STYLE.md", "structure.json", "templates/chat-thread.tsx", "templates/end-card.tsx",
            "templates/icon-to-phone.tsx",
        ],
        "launch.living-catalogue" => &[
            "STYLE.md", "structure.json", "templates/daylight-box.tsx", "templates/inline-sentence.tsx",
            "templates/light-beam.tsx", "templates/mark-form.tsx", "templates/panel-reveal.tsx",
            "templates/product-pages.tsx", "templates/room-showcase.tsx", "templates/split-canvas.tsx",
            "templates/swatch-fan.tsx", "templates/vase-landing-endcard.tsx",
        ],
        "launch.status-morph" => &[
            "STYLE.md", "structure.json", "templates/status-morph.tsx",
        ],
        "reel.typed-story" => &[
            "STYLE.md", "structure.json", "build_audio.py", "templates/end-card.tsx",
            "templates/typed-story.tsx",
        ],
        "launch.lock-screen" => &[
            "STYLE.md", "structure.json", "templates/end-card.tsx", "templates/lens-fx.glsl",
            "templates/lock-screen.tsx", "templates/timeline.example.tsx",
        ],
        "launch.floating-screens" => &[
            "STYLE.md", "structure.json", "templates/air-screens.tsx",
        ],
        "reel.nature-documentary" => &[
            "STYLE.md", "structure.json", "templates/captions-overlay.tsx", "templates/foreground-overlay.tsx",
            "templates/specimen-label.tsx", "templates/title-card.tsx",
        ],
        "reel.fair-share" => &[
            "STYLE.md", "structure.json", "bake.mjs", "build-scene.mjs", "synth-audio.mjs",
            "templates/fair-share.tsx",
        ],
        "reel.two-lives" => &[
            "STYLE.md", "structure.json", "templates/closing-merge.tsx", "templates/opening-names.tsx",
            "templates/seam-effect.tsx", "templates/unsaid-text.tsx",
        ],
        "reel.endless-zoom" => &[
            "STYLE.md", "structure.json", "build_audio.py", "check_joins.py", "corner-grid.py",
            "templates/endless-zoom.tsx",
        ],
        "launch.noise-to-calm" => &[
            "STYLE.md", "structure.json", "templates/card-counter.tsx", "templates/end-card.tsx",
            "templates/glitch-headline.tsx", "templates/reel-column.tsx",
        ],
        "reel.paper-hands" => &[
            "STYLE.md", "structure.json", "templates/align-close.tsx", "templates/blueprint-tunnel.tsx",
            "templates/fold-and-tear.tsx", "templates/opening-fold.tsx",
        ],
        id if id.starts_with("scene.") => &["scene.tsx"],
        _ => &[],
    };
    Details {
        instructions: field(recipe, "prompt"),
        inputs: recipe["inputs"].as_array().expect("bundled recipe inputs")
            .iter().map(|input| input.as_str().expect("bundled recipe input")).collect(),
        files,
    }
}

pub(crate) fn recipe_install(cli: &Path, project: &Path, recipe: &Value, inputs: &[String]) -> Result<Command> {
    let required = details(recipe).inputs;
    ensure!(required.len() == inputs.len(), "Recipe input form is incomplete.");
    let mut command = Command::new(cli);
    command.args(["recipes", "run", field(recipe, "id"), "--project"]).arg(project);
    for (key, value) in required.into_iter().zip(inputs) {
        ensure!(!value.trim().is_empty(), "Enter a value for {key}.");
        ensure!(value.len() <= 2048, "Shorten the {key} value to 2 KB.");
        command.args(["--input", &format!("{key}={}", value.trim())]);
    }
    Ok(command)
}

pub(crate) fn run_cli(mut command: Command) -> Result<Value> {
    let output = command.stdin(Stdio::null()).output().context("Run the Plastic CLI")?;
    ensure!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr).trim());
    serde_json::from_slice(&output.stdout).context("Read the Plastic CLI result")
}

struct Remix {
    recipe: &'static Value,
    fields: Vec<String>,
    media: Vec<PathBuf>,
    new_project: bool,
}

impl Remix {
    fn open(self, cli: &Path, mut path: PathBuf) -> Result<()> {
        if self.new_project {
            if path.extension().is_none() {
                path.set_extension("plastic");
            }
            ensure!(path.extension().is_some_and(|ext| ext == "plastic"), "Use a .plastic project folder.");
            ensure!(matches!(path.symlink_metadata(), Err(error) if error.kind() == std::io::ErrorKind::NotFound),
                "That project path already exists.");
            let name = path.file_stem().and_then(|name| name.to_str()).context("Name the remix project.")?;
            let mut create = Command::new(cli);
            create.args(["project", "create", "--out"]).arg(&path).arg("--").arg(name);
            run_cli(create)?;
        } else {
            ensure!(path.join("project.json").is_file(), "Choose a Plastic project folder.");
        }
        self.install(cli, &path).with_context(|| format!("Remix {}", path.display()))
    }

    fn install(self, cli: &Path, path: &Path) -> Result<()> {
        let result = run_cli(recipe_install(cli, path, self.recipe, &self.fields)?)?;
        if !self.media.is_empty() {
            let project = plastic_core::model::Project::load(path)?;
            let mut known: std::collections::HashSet<_> = project.media.keys()
                .filter_map(|id| project.media_path(path, id)?.canonicalize().ok()).collect();
            let mut unique = Vec::new();
            for file in self.media {
                let file = file.canonicalize().with_context(|| format!("Read {}", file.display()))?;
                ensure!(file.is_file(), "Choose a file for starter media.");
                if known.insert(file.clone()) { unique.push(file); }
            }
            if !unique.is_empty() {
                let mut add = Command::new(cli);
                add.args(["media", "add"]).arg(path).arg("--").args(unique);
                run_cli(add)?;
            }
        }
        let prompt = result["prompt"].as_str().context("The installed recipe has no draft.")?;
        chat::dashboard::launch_editor(path, prompt)
    }
}

enum RecipePreview {
    Empty,
    Rendering,
    Failed(String),
    Ready(Box<Player>),
}

pub(crate) struct Browser {
    fonts: t::Fonts,
    focus: FocusHandle,
    search: editing::TextField,
    kind: Kind,
    length: FormatFilter,
    aspect: FormatFilter,
    format_menu: Option<FormatAxis>,
    catalog_scroll: gpui::ScrollHandle,
    selected: Option<&'static Value>,
    inputs: Vec<(FocusHandle, editing::TextField)>,
    media: Vec<PathBuf>,
    starting: bool,
    error: Option<String>,
    preview: RecipePreview,
    preview_in_flight: bool,
    preview_frames: Option<Task<()>>,
    seek_focus: FocusHandle,
    no_activate: bool,
    observing_activity: bool,
    show_details: bool,
}

impl Browser {
    pub(crate) fn new(fonts: t::Fonts, cx: &mut Context<Self>) -> Self {
        Self { fonts, focus: cx.focus_handle(), search: editing::TextField::new("", false),
            kind: Kind::All, length: FormatFilter::Any, aspect: FormatFilter::Any, format_menu: None,
            catalog_scroll: Default::default(),
            selected: None, inputs: vec![], media: vec![], starting: false, error: None,
            preview: RecipePreview::Empty, preview_in_flight: false, preview_frames: None, seek_focus: cx.focus_handle(),
            no_activate: std::env::args_os().any(|arg| arg == "--no-activate"), observing_activity: false,
            show_details: false,
        }
    }

    fn load_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(recipe) = self.selected else { return };
        self.preview_frames = None;
        if let RecipePreview::Ready(mut player) = std::mem::replace(&mut self.preview, RecipePreview::Rendering) {
            player.close(window);
        }
        cx.notify();
        if self.preview_in_flight { return; }
        let id = field(recipe, "id");
        self.preview_in_flight = true;
        cx.spawn_in(window, async move |this, cx| {
            let clip = cx.background_executor().spawn(async move {
                if Kind::of(id) == Kind::Grade {
                    return Clip::grade(id);
                }
                let cli = chat::plastic_cli().context("The Plastic CLI was not found")?;
                let mut command = Command::new(cli);
                command.env("PATH", chat::tool_path()?).args(["recipes", "preview", id]);
                let result = run_cli(command)?;
                let path = result["path"].as_str().context("The preview result has no video file")?;
                Clip::open(Path::new(path))
            }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.preview_in_flight = false;
                if this.selected.is_some_and(|recipe| field(recipe, "id") == id) {
                    this.preview = match clip.and_then(|clip| Player::new(clip, this.no_activate)) {
                        Ok((player, frames)) => {
                            // Apply worker results before rendering so both the player and its
                            // observers see the new frame on the same notification.
                            this.preview_frames = Some(cx.spawn_in(window, async move |browser, cx| {
                                loop {
                                    let result = frames.recv().await
                                        .unwrap_or_else(|_| Err(anyhow::anyhow!("Preview playback stopped")));
                                    let failed = result.is_err();
                                    if browser.update_in(cx, |browser, window, cx| {
                                        if let RecipePreview::Ready(player) = &mut browser.preview {
                                            player.complete_frame(result, window);
                                            cx.notify();
                                        }
                                    }).is_err() || failed { break; }
                                }
                            }));
                            RecipePreview::Ready(Box::new(player))
                        }
                        Err(error) => RecipePreview::Failed(format!("{error:#}")),
                    };
                } else if this.selected.is_some() {
                    this.load_preview(window, cx);
                }
                cx.notify();
            });
        }).detach();
    }

    fn preview_action(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        if let RecipePreview::Ready(player) = &mut self.preview {
            player.act(action, window);
            cx.notify();
        }
    }

    fn seek_bar(&self, player: &Player, cx: &mut Context<Self>) -> impl IntoElement {
        let measured: Rc<Cell<Option<Bounds<Pixels>>>> = Rc::default();
        let draw = measured.clone();
        let press = measured.clone();
        let fraction = (player.position() / player.duration()) as f32;
        let bar = gpui::canvas(
            move |bounds, _, _| { draw.set(Some(bounds)); },
            move |bounds, (), window, _| {
                let origin = bounds.origin + gpui::point(px(0.), px(9.));
                let bar = Bounds::new(origin, gpui::size(bounds.size.width, px(4.)));
                window.paint_quad(gpui::fill(bar, rgb(t::ACCENT)));
                let played = Bounds::new(origin, gpui::size(bounds.size.width * fraction, px(4.)));
                window.paint_quad(gpui::fill(played, rgb(t::SELECTION)));
            },
        ).absolute().size_full();

        t::keyboard_button(div().id("recipe-preview-seek"))
            .track_focus(&self.seek_focus).relative().flex_1().h(px(24.)).cursor_pointer().child(bar)
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                window.focus(&this.seek_focus);
                if let RecipePreview::Ready(player) = &mut this.preview {
                    player.scrubbing = true;
                }
                this.seek_pointer(press.get(), event.position.x, window, cx);
            }))
            .on_mouse_move(cx.listener(move |this, event: &gpui::MouseMoveEvent, window, cx| {
                if matches!(&this.preview, RecipePreview::Ready(player) if player.scrubbing)
                    && event.pressed_button == Some(MouseButton::Left)
                {
                    this.seek_pointer(measured.get(), event.position.x, window, cx);
                }
            }))
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                let RecipePreview::Ready(player) = &this.preview else { return };
                let at = match event.keystroke.key.as_str() {
                    "left" => player.position() - 0.25,
                    "right" => player.position() + 0.25,
                    "home" => 0.,
                    "end" => player.duration(),
                    _ => return,
                };
                this.preview_action(Action::Seek(at), window, cx);
                cx.stop_propagation();
            }))
    }

    fn seek_pointer(&mut self, bounds: Option<Bounds<Pixels>>, x: Pixels, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(bounds), RecipePreview::Ready(player)) = (bounds, &self.preview) else { return };
        let fraction = f64::from(f32::from(x - bounds.origin.x) / f32::from(bounds.size.width).max(1.));
        self.preview_action(Action::Seek(fraction * player.duration()), window, cx);
    }

    fn preview_element(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let available = (f32::from(window.viewport_size().width) - t::PAGE_PAD * 2.)
            .min(t::PAGE_MAX) - 2. * (t::XS + t::XL + 1.);
        let footprint = |aspect: f32| {
            let width = (PICTURE_HEIGHT * aspect).min(available).max(1.);
            (px(width), px(width / aspect))
        };
        let expected_aspect = if self.selected.is_some_and(|recipe| field(recipe, "id") == "match-cut-sfx-edit") {
            4. / 3.
        } else { 16. / 9. };
        let (w, h) = footprint(expected_aspect);
        let player = match &self.preview {
            RecipePreview::Empty => return div().into_any_element(),
            RecipePreview::Rendering => return div().flex().flex_col().gap(px(t::XS))
                .child(div().w(w).h(h).mx_auto().flex_none().rounded(px(t::CONTROL_RADIUS))
                    .bg(rgb(t::SUNKEN)).flex().items_center().justify_center()
                    .child(div().w(px(226.)).child(chrome::panel_state(Icon::Play, false,
                        "Rendering preview", "Preparing a short example of this recipe.").child(chrome::skeleton_rows()))))
                .child(div().h(px(28.)).flex().items_center().gap(px(t::MD))
                    .children([36., 120., 72.].map(|width| div().h(px(t::MD)).w(px(width))
                        .rounded_full().bg(rgb(t::ELEVATED)))))
                .child(chrome::meta_text(self.preview_source_label())).into_any_element(),
            RecipePreview::Failed(error) => return self.preview_error(error, cx),
            RecipePreview::Ready(player) => player,
        };
        if let Some(error) = &player.error {
            return self.preview_error(error, cx);
        }
        let full = player.fullscreen(window);
        let (w, h) = footprint(player.aspect());
        let picture = div().w_full().bg(rgb(t::GUTTER)).flex().items_center().justify_center()
            .when(full, |view| view.flex_1().min_h(px(0.)))
            .when(!full, |view| view.w(w).h(h).mx_auto().relative()
                .flex_none().rounded(px(t::CONTROL_RADIUS)).overflow_hidden())
            .child(player.image.as_ref().map_or_else(
                || div().text_color(rgb(t::SECONDARY)).child("Loading video…").into_any_element(),
                |image| img(image.clone()).size_full().object_fit(gpui::ObjectFit::Contain).into_any_element(),
            )).when(!full, |view| view.child(div().absolute().inset_0().rounded(px(t::CONTROL_RADIUS))
                .border_1().border_color(gpui::rgba(t::MEDIA_EDGE))));
        div().flex().flex_col().gap(px(t::XS)).min_h(px(0.))
            .when(full, |view| view.flex_1())
            .child(picture)
            .child(div().h(px(28.)).flex().items_center().gap(px(t::XS))
                .child(t::keyboard_button(text_button("recipe-preview-play", if player.playing() { "Pause" } else { "Play" }))
                    .on_click(cx.listener(|this, _, window, cx| this.preview_action(Action::TogglePlay, window, cx))))
                .child(self.seek_bar(player, cx))
                .child(chrome::number(&self.fonts.mono, 200., format!("{} / {}",
                    chrome::timecode_secs(player.position()), chrome::timecode_secs(player.duration())))
                    .whitespace_nowrap())
                .child(t::keyboard_button(text_button("recipe-preview-mute", if player.muted() { "Unmute" } else { "Mute" }))
                    .on_click(cx.listener(|this, _, window, cx| this.preview_action(Action::ToggleMute, window, cx))))
                .child(t::keyboard_button(text_button("recipe-preview-fullscreen",
                    if window.is_fullscreen() { "Exit fullscreen" } else { "Fullscreen" }))
                    .on_click(cx.listener(|this, _, window, cx| this.preview_action(Action::Fullscreen, window, cx)))))
            .when(!full, |view| view.child(chrome::meta_text(self.preview_source_label())))
            .when_some(player.audio_error(), |view, error| view.child(div().text_color(rgb(t::WARNING)).child(error.to_owned())))
            .into_any_element()
    }

    fn preview_source_label(&self) -> &'static str {
        match self.selected.map(|recipe| Kind::of(field(recipe, "id"))) {
            Some(Kind::Scene) => "Rendered from the included scene.",
            Some(Kind::Grade) => "This grade is applied to Plastic’s generated still-life footage.",
            _ => "Rendered with generated sample media.",
        }
    }

    fn format_filter(&self, axis: FormatAxis, cx: &Context<Self>) -> gpui::Div {
        let label = axis.label();
        let selected = match axis { FormatAxis::Length => self.length, FormatAxis::Aspect => self.aspect };
        let open = self.format_menu == Some(axis);
        div().relative()
            .child(t::keyboard_button(text_button(("recipe-format", axis as usize),
                if selected == FormatFilter::Any { format!("{} ▾", selected.label(axis)) }
                else { format!("{label}: {} ▾", selected.label(axis)) }))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.format_menu = (!open).then_some(axis);
                    cx.notify();
                })))
            .when(open, |trigger| trigger.child(div().absolute().top_full().right_0().size(px(0.))
                .child(gpui::deferred(gpui::anchored().anchor(gpui::Corner::TopRight)
                    .snap_to_window_with_margin(px(t::MD))
                    .child(chrome::panel_card().occlude().shadow_lg().p(px(t::XS)).gap(px(t::XS)).w(px(148.))
                        .children(FormatFilter::OPTIONS.map(|option| {
                            t::keyboard_button(chrome::ghost_button(("recipe-format-choice", option as usize), option.label(axis)))
                                .justify_start().when(selected == option, |el| el.bg(rgb(t::ACCENT)).text_color(rgb(t::TEXT)))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    match axis { FormatAxis::Length => this.length = option, FormatAxis::Aspect => this.aspect = option }
                                    this.format_menu = None;
                                    this.catalog_scroll.set_offset(gpui::point(px(0.), px(0.)));
                                    cx.notify();
                                }))
                        }))))
                    .priority(1))))
    }

    fn preview_error(&self, error: &str, cx: &mut Context<Self>) -> AnyElement {
        chrome::panel_state(Icon::Play, true, "Preview unavailable", "Try rendering the example again.")
            .child(chrome::flex_row()
                .child(t::keyboard_button(text_button("recipe-preview-retry", "Try again"))
                    .on_click(cx.listener(|this, _, window, cx| this.load_preview(window, cx))))
                .child(t::keyboard_button(text_button("recipe-preview-details", if self.show_details { "Hide details" } else { "Details" }))
                    .on_click(cx.listener(|this, _, _, cx| { this.show_details = !this.show_details; cx.notify(); }))))
            .when(self.show_details, |state| state.child(chrome::meta_text(error.to_owned())))
            .into_any_element()
    }

    fn start(&mut self, new_project: bool, window: &Window, cx: &mut Context<Self>) {
        if self.starting { return; }
        let Some(recipe) = self.selected else { return };
        let Some(cli) = chat::plastic_cli() else {
            self.error = Some("The Plastic CLI was not found.".into());
            cx.notify();
            return;
        };
        let fields = self.inputs.iter().map(|(_, field)| field.text.clone()).collect::<Vec<_>>();
        if let Err(error) = recipe_install(&cli, Path::new("unselected"), recipe, &fields) {
            self.error = Some(format!("{error:#}"));
            cx.notify();
            return;
        }
        let remix = Remix { recipe, fields, media: self.media.clone(), new_project };
        self.starting = true;
        self.error = None;
        if new_project {
            let root = std::env::var_os("PLASTIC_LIBRARY").or_else(|| std::env::var_os("HOME"))
                .map_or_else(|| PathBuf::from("/"), PathBuf::from);
            let name = format!("{}.plastic", field(recipe, "name"));
            let picked = cx.prompt_for_new_path(&root, Some(&name));
            cx.spawn_in(window, async move |this, cx| {
                let path = picked.await.ok().and_then(Result::ok).flatten();
                finish_remix(this, cx, cli, path, remix).await;
            }).detach();
        } else {
            let picked = cx.prompt_for_paths(gpui::PathPromptOptions {
                files: false, directories: true, multiple: false, prompt: Some("Choose a Plastic project".into()),
            });
            cx.spawn_in(window, async move |this, cx| {
                let path = picked.await.ok().and_then(Result::ok).flatten().and_then(|paths| paths.into_iter().next());
                finish_remix(this, cx, cli, path, remix).await;
            }).detach();
        }
        cx.notify();
    }
}

async fn finish_remix(this: gpui::WeakEntity<Browser>, cx: &mut gpui::AsyncWindowContext,
    cli: PathBuf, path: Option<PathBuf>, remix: Remix) {
    let result = if let Some(path) = path {
        cx.background_executor().spawn(async move { remix.open(&cli, path) }).await.map(|()| true)
    } else {
        Ok(false)
    };
    let _ = this.update_in(cx, |this, window, cx| {
        this.starting = false;
        match result {
            Ok(true) => window.remove_window(),
            Ok(false) => {}
            Err(error) => this.error = Some(format!("{error:#}")),
        }
        cx.notify();
    });
}

impl Render for Browser {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.observing_activity {
            cx.observe_window_activation(window, |this, window, cx| {
                if let RecipePreview::Ready(player) = &mut this.preview {
                    if !window.is_window_active() {
                        player.suspend_audio();
                        player.scrubbing = false;
                    }
                    cx.notify();
                }
            }).detach();
            self.observing_activity = true;
        }
        let root = chrome::utility_window(&self.fonts.ui)
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| {
                if let RecipePreview::Ready(player) = &mut this.preview
                    && std::mem::take(&mut player.scrubbing)
                {
                    cx.notify();
                }
            }))
            .on_mouse_move(cx.listener(|this, event: &gpui::MouseMoveEvent, _, cx| {
                if event.pressed_button != Some(MouseButton::Left)
                    && let RecipePreview::Ready(player) = &mut this.preview
                    && std::mem::take(&mut player.scrubbing)
                {
                    cx.notify();
                }
            }));
        if let RecipePreview::Ready(player) = &mut self.preview {
            player.tick(window);
            if player.fullscreen(window) {
                return root.pt_0().child(div().size_full().child(self.preview_element(window, cx)));
            }
        }
        if let Some(recipe) = self.selected {
            let details = details(recipe);
            return root.child(chrome::utility_content()
                .child(chrome::flex_row().justify_between()
                    .child(div().flex().flex_col().gap(px(t::XS)).min_w(px(0.))
                        .child(chrome::page_heading(field(recipe, "name")))
                        .child(chrome::meta_text(Kind::of(field(recipe, "id")).label())))
                    .child(t::keyboard_button(text_button("recipe-back", "Back to recipes"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        if !this.starting {
                            this.preview_frames = None;
                            if let RecipePreview::Ready(mut player) = std::mem::replace(&mut this.preview, RecipePreview::Empty) {
                                player.close(window);
                            }
                            this.selected = None;
                            cx.notify();
                        }
                    }))))
                .child(div().id("recipe-details").flex_1().min_h(px(0.)).overflow_y_scroll()
                    .flex().flex_col().gap(px(t::XL)).p(px(t::XS))
                    .child(chrome::panel_card().flex_none()
                    .child(self.preview_element(window, cx))
                    )
                    .child(chrome::panel_card().flex_none()
                    .child(chrome::heading("You bring"))
                    .children(details.inputs.into_iter().enumerate().map(|(index, input)| {
                        let (focus, field) = &self.inputs[index];
                        div().flex().flex_col().gap(px(t::XS)).child(input.to_owned())
                            .child(div().id(("recipe-input", index)).track_focus(focus).tab_index(0)
                                .border_1().border_color(rgb(t::FIELD_EDGE)).bg(rgb(t::SUNKEN))
                                .rounded(px(t::SM)).p(px(t::SM))
                                .focus(t::focus_ring)
                                .child(chat::field_text(field, focus.is_focused(window), "Enter recipe input…"))
                                .on_click(cx.listener(move |this, _, window, _| window.focus(&this.inputs[index].0)))
                                .on_key_down(cx.listener(move |this, event: &gpui::KeyDownEvent, _, cx| {
                                    if this.starting { return; }
                                    let paste = || crate::text_commands::paste(cx);
                                    if let editing::FieldKey::Copy(text) = this.inputs[index].1.key(&event.keystroke, paste) {
                                        crate::text_commands::copy(cx, text);
                                    }
                                    cx.notify();
                                })))
                    }))
                    .child(div().flex().flex_wrap().gap(px(t::MD)).items_center()
                    .pt(px(t::MD)).border_t_1().border_color(gpui::rgba(t::BORDER))
                    .child(t::keyboard_button(text_button("recipe-starter", "Choose starter media…"))
                        .on_click(cx.listener(|this, _, window, cx| {
                            if this.starting { return; }
                            let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
                                files: true, directories: false, multiple: true, prompt: Some("Choose starter media".into()),
                            });
                            cx.spawn_in(window, async move |this, cx| {
                                if let Ok(Ok(Some(paths))) = paths.await {
                                    let _ = this.update_in(cx, |this, _, cx| {
                                        this.media = paths;
                                        cx.notify();
                                    });
                                }
                            }).detach();
                        })))
                    .child(chrome::meta_text(if self.media.is_empty() { "No starter media selected".into() }
                        else { format!("{} files selected", self.media.len()) }))
                    .when(!self.media.is_empty(), |row| row.child(t::keyboard_button(text_button("recipe-clear-media", "Clear"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            if !this.starting { this.media.clear(); cx.notify(); }
                        }))))))
                    .child(chrome::panel_card().flex_none()
                        .child(chrome::heading("What’s in it"))
                        .child(chrome::body_text(details.instructions.to_owned()).max_w(px(t::PROSE_MAX)))
                        .children(details.files.iter().map(|file| chrome::meta_text(*file)))))
                .child(div().flex().flex_none().items_center().justify_between().gap(px(t::MD))
                    .p(px(t::LG)).bg(rgb(t::SURFACE)).rounded(px(t::CONTROL_RADIUS))
                    .border_1().border_color(gpui::rgba(t::BORDER_STRONG))
                    .child(chrome::meta_text("Start from this recipe").flex_1())
                    .child(t::keyboard_button(text_button("recipe-start-existing", "Use existing project"))
                        .on_click(cx.listener(|this, _, window, cx| this.start(false, window, cx))))
                    .child(t::keyboard_button(chrome::primary_button("recipe-start-new", if self.starting { "Starting…" } else { "Start new remix" }))
                        .on_click(cx.listener(|this, _, window, cx| this.start(true, window, cx)))))
                .when_some(self.error.as_ref(), |view, error| view.child(chrome::meta_text(error.clone()).text_color(rgb(t::ERROR)))));
        }
        let scroll = &self.catalog_scroll;
        let mut filters = div().flex().gap(px(t::XS));
        for (kind, name) in Kind::OPTIONS {
            filters = filters.child(t::keyboard_button(text_button(name, name))
                .when(self.kind == kind, |button| button.bg(rgb(t::ACCENT)).border_color(gpui::rgba(t::BORDER_STRONG)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.kind = kind;
                    this.catalog_scroll.set_offset(gpui::point(px(0.), px(0.)));
                    cx.notify();
                })));
        }
        let available = (f32::from(window.viewport_size().width) - t::PAGE_PAD * 2.)
            .min(t::PAGE_MAX) - t::XS * 2.;
        let columns = (available / 204.).floor().clamp(1., 4.);
        let width = ((available - t::LG * (columns - 1.)) / columns).floor().max(0.);
        let card = |recipe: &'static Value| {
                let id = field(recipe, "id");
                let inputs = recipe["inputs"].as_array().map_or(0, Vec::len);
                t::keyboard_button(chrome::panel_card().id(id).w(px(width)).p(px(t::LG)).flex_none()
                    .cursor_pointer().hover(|s| s.bg(rgb(t::RAISED)))
                    .child(recipe_thumbnail(id))
                    .child(div().flex().flex_col().gap(px(t::XS))
                        .child(chrome::heading(field(recipe, "name")).truncate())
                        .child(chrome::meta_text(format!("{} · {inputs} {}", if id == "match-cut-sfx-edit" { "18.4 s · 4:3" }
                            else { Kind::of(id).label() },
                            if inputs == 1 { "input" } else { "inputs" })))))
                .border_color(gpui::rgba(t::BORDER_STRONG))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.selected = Some(recipe);
                    this.format_menu = None;
                    this.show_details = false;
                    this.inputs = details(recipe).inputs.into_iter()
                        .map(|_| (cx.focus_handle(), editing::TextField::new("", false))).collect();
                    this.media.clear();
                    this.error = None;
                    this.load_preview(window, cx);
                }))
        };
        let mut groups = Vec::new();
        for kind in [Kind::Edit, Kind::Grade, Kind::Scene] {
            if self.kind != Kind::All && self.kind != kind { continue; }
            let cards = matching(&self.search.text, kind)
                .filter(|recipe| self.length.accepts(recipe) && self.aspect.accepts(recipe))
                .map(card).collect::<Vec<_>>();
            if !cards.is_empty() {
                groups.push(div().flex().flex_col().gap(px(t::MD))
                    .child(chrome::heading(kind.group()))
                    .child(div().flex().flex_wrap().gap(px(t::LG)).children(cards)));
            }
        }
        let has_more = recipes_below_fold(scroll.max_offset().height, scroll.offset().y);
        let painted_scroll = scroll.clone();
        let entity = cx.entity().downgrade();
        root.on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, _, cx| {
            if event.keystroke.key == "escape" && this.format_menu.take().is_some() { cx.notify(); }
        })).child(chrome::utility_content()
            .child(div().flex().flex_col().gap(px(t::XS))
                .child(chrome::page_heading("Recipes"))
                .child(chrome::meta_text("Start from a color grade, an edit, or a scene.")))
            .child(chrome::flex_row().gap(px(t::LG)).flex_wrap()
            .child(div().id("recipe-search").track_focus(&self.focus).tab_index(0)
                .flex_1().min_w(px(220.)).flex().items_center().gap(px(t::MD)).h(px(36.)).px(px(t::LG))
                .border_1().border_color(rgb(t::FIELD_EDGE)).rounded(px(t::CONTROL_RADIUS))
                .bg(rgb(t::SUNKEN)).focus(t::focus_ring)
                .child(Icon::Search.draw(rgb(t::TERTIARY), 14.))
                .child(chat::field_text(&self.search, self.focus.is_focused(window), "Search recipes"))
                .on_click(cx.listener(|this, _, window, _| window.focus(&this.focus)))
                .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, _, cx| {
                    let paste = || crate::text_commands::paste(cx);
                    let result = this.search.key(&event.keystroke, paste);
                    if let editing::FieldKey::Copy(text) = result {
                        crate::text_commands::copy(cx, text);
                    }
                    this.catalog_scroll.set_offset(gpui::point(px(0.), px(0.)));
                    cx.notify();
                })))
            .child(self.format_filter(FormatAxis::Length, cx))
            .child(self.format_filter(FormatAxis::Aspect, cx)))
            .child(filters)
            .child(div().on_children_prepainted(move |_, window, _| {
                    if recipes_below_fold(painted_scroll.max_offset().height, painted_scroll.offset().y) != has_more {
                        let entity = entity.clone();
                        window.on_next_frame(move |_, cx| {
                            if let Some(entity) = entity.upgrade() { entity.update(cx, |_, cx| cx.notify()); }
                        });
                    }
                }).id("recipe-results").flex_1().min_h(px(0.)).overflow_y_scroll()
                .track_scroll(scroll).p(px(t::XS)).pb(px(CATALOG_END_PAD)).flex().flex_col().gap(px(t::XL))
                .on_scroll_wheel(cx.listener(|_, _, window, cx| {
                    let entity = cx.entity().downgrade();
                    window.on_next_frame(move |_, cx| {
                        if let Some(entity) = entity.upgrade() { entity.update(cx, |_, cx| cx.notify()); }
                    });
                }))
                .when(groups.is_empty(), |list| list.child(chrome::panel_card()
                    .child(chrome::panel_state(Icon::Search, false, "No recipes found", "Try another search or clear the filters.")
                        .child(div().child(t::keyboard_button(chrome::primary_button("reset-recipe-filters", "Clear filters"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.kind = Kind::All;
                                this.length = FormatFilter::Any;
                                this.aspect = FormatFilter::Any;
                                this.search = editing::TextField::new("", false);
                                cx.notify();
                            })))))))
                .children(groups))
            // Keep the fold fixed when the cue disappears at the last row.
            .child(div().flex_none().h(px(31.)).flex().justify_end()
                .when(has_more, |footer| footer.pt(px(t::XS)).border_t_1()
                    .border_color(gpui::rgba(t::BORDER)).child(
                t::keyboard_button(chrome::ghost_button("more-recipes", "More recipes"))
                    .child(Icon::Down.draw(rgb(t::SECONDARY), 14.))
                    .on_click(cx.listener(|this, _, _, cx| {
                        let scroll = &this.catalog_scroll;
                        let y = (scroll.offset().y - scroll.bounds().size.height * 0.8)
                            .max(-last_recipe_offset(scroll.max_offset().height));
                        scroll.set_offset(gpui::point(px(0.), y));
                        cx.notify();
                    }))))))
    }
}

#[cfg(test)]
#[test]
fn u4_recipe_browser_filters_the_bundled_catalog() {
    let ids = |query, kind| matching(query, kind).map(|recipe| field(recipe, "id")).collect::<Vec<_>>();
    assert_eq!(ids("  GOLDen hour  ", Kind::All), ["grade.golden-hour", "scene.outdoor-golden-hour"]);
    assert_eq!(ids("golden hour", Kind::Scene), ["scene.outdoor-golden-hour"]);
    assert_eq!(ids("day-for-night", Kind::Grade), ["grade.day-for-night"]);
    assert_eq!(ids("", Kind::Edit), ["match-cut-sfx-edit", "reel.creator-tutorial", "reel.lyric-collage",
        "reel.founder-story", "reel.retro-explainer", "reel.recreate-reference", "reel.app-journey",
        "reel.motion-design", "launch.story-film", "launch.centered-mark", "launch.dark-orbit", "reel.visual-essay",
        "launch.shape-cuts", "reel.story-trailer", "reel.field-notes", "launch.product-orbit", "launch.archive-film",
        "reel.big-type", "reel.lyric-stage", "launch.name-parade", "launch.chat-story", "launch.living-catalogue",
        "launch.status-morph", "reel.typed-story", "launch.lock-screen", "launch.floating-screens",
        "reel.nature-documentary", "reel.fair-share", "reel.two-lives", "reel.endless-zoom", "launch.noise-to-calm",
        "reel.paper-hands"]);
    assert_eq!(ids("launch", Kind::All), ["launch.story-film", "launch.centered-mark", "launch.dark-orbit",
        "launch.shape-cuts", "launch.product-orbit", "launch.archive-film", "launch.name-parade",
        "launch.chat-story", "launch.living-catalogue", "launch.status-morph", "launch.lock-screen",
        "launch.floating-screens", "launch.noise-to-calm"]);
    assert_eq!(ids("founder", Kind::Scene), Vec::<&str>::new());
    assert!(ids("unavailable recipe", Kind::All).is_empty());
}

#[cfg(test)]
#[test]
fn recipe_format_filters_distinguish_fixed_output_from_source_dependent_recipes() {
    let fixed = matching("", Kind::All).filter(|recipe| FormatFilter::Fixed.accepts(recipe))
        .map(|recipe| field(recipe, "id")).collect::<Vec<_>>();
    assert_eq!(fixed, ["match-cut-sfx-edit"]);
    assert_eq!(matching("", Kind::All).filter(|recipe| FormatFilter::Flexible.accepts(recipe)).count(), catalog().len() - 1);
    assert_eq!(FormatFilter::Fixed.label(FormatAxis::Length), "18.4 seconds");
    assert_eq!(FormatFilter::Fixed.label(FormatAxis::Aspect), "4:3");
}

#[cfg(test)]
#[test]
fn u4_recipe_details_show_inputs_and_included_files() {
    let entry = matching("match-cut-sfx-edit", Kind::Edit).next().unwrap();
    let details = details(entry);
    assert_eq!(details.inputs, ["media", "soundtrack", "effects"]);
    assert_eq!(details.files, ["MATCH-CUT.md", "structure.json", "templates/caption.jsx",
        "shaders/film.glsl", "shaders/shaders.json"]);
    assert!(details.instructions.contains("at least four supplied action clips"));
}

#[cfg(test)]
#[test]
fn u4_reel_recipes_list_their_kit_and_inputs() {
    let entry = matching("reel.lyric-collage", Kind::Edit).next().unwrap();
    let lyric = details(entry);
    assert_eq!(lyric.inputs, ["song", "lyrics"]);
    assert_eq!(lyric.files.len(), 7);
    let entry = matching("reel.founder-story", Kind::Edit).next().unwrap();
    assert_eq!(details(entry).inputs, ["script", "product"]);
    assert_eq!(details(entry).files, ["STYLE.md", "structure.json", "templates/captions.tsx", "templates/card.tsx"]);
    let entry = matching("reel.retro-explainer", Kind::Edit).next().unwrap();
    assert_eq!(details(entry).inputs, ["topic", "script"]);
    assert_eq!(details(entry).files.len(), 11);
    let entry = matching("reel.recreate-reference", Kind::Edit).next().unwrap();
    assert_eq!(details(entry).inputs, ["reference", "rules"]);
    assert_eq!(details(entry).files, ["PROCESS.md", "shotlist.md", "templates/onion-skin.tsx"]);
    let recipes = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../recipes");
    for id in ["reel.app-journey", "reel.motion-design", "reel.visual-essay", "launch.story-film",
        "launch.centered-mark", "launch.dark-orbit", "launch.shape-cuts", "reel.story-trailer", "reel.field-notes",
        "launch.product-orbit", "launch.archive-film", "reel.big-type", "reel.lyric-stage", "launch.name-parade",
        "launch.chat-story", "launch.living-catalogue", "launch.status-morph", "reel.typed-story",
        "launch.lock-screen", "launch.floating-screens", "reel.nature-documentary", "reel.fair-share",
        "reel.two-lives", "reel.endless-zoom", "launch.noise-to-calm", "reel.paper-hands"] {
        let entry = matching(id, Kind::Edit).next().unwrap();
        let folder = recipes.join(id.split_once('.').unwrap().1);
        let mut on_disk: Vec<_> = std::fs::read_dir(&folder).unwrap().map(|file| file.unwrap())
            .filter(|file| file.path().is_file()).map(|file| file.file_name().into_string().unwrap()).collect();
        on_disk.extend(std::fs::read_dir(folder.join("templates")).unwrap()
            .map(|file| format!("templates/{}", file.unwrap().file_name().into_string().unwrap())));
        on_disk.sort();
        let mut listed = details(entry).files.to_vec();
        listed.sort_unstable();
        assert_eq!(listed, on_disk, "{id}");
    }
}

#[cfg(test)]
#[test]
fn u4_recipe_remix_requires_inputs_and_passes_them_as_data() -> Result<()> {
    let entry = matching("brighter-darker", Kind::Grade).next().unwrap();
    let cli = Path::new("/bin/plastic");
    let project = Path::new("/work/my project.plastic");
    assert!(recipe_install(cli, project, entry, &["clip".into(), "".into()]).is_err());
    let command = recipe_install(cli, project, entry, &["A wide shot".into(), "--brighter=2".into()])?;
    assert_eq!(command.get_args().collect::<Vec<_>>(), ["recipes", "run", "grade.brighter-darker",
        "--project", "/work/my project.plastic", "--input", "clip=A wide shot", "--input", "direction=--brighter=2"]);
    Ok(())
}

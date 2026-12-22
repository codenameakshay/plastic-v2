use plastic_core::model::{ShaderItem, ShaderRegion};
use plastic_media::cancel::Cancel;
use plastic_media::code::{CodeClip, CodeRenderer, lint_source_findings, renderer_key};
use plastic_render::pass::validate_shader;
use std::collections::BTreeMap;
use std::fs;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn template_source(repo: &Path, name: &str) -> String {
    let path = repo.join("recipes/creator-tutorial/templates").join(name);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

fn replace_once(source: &str, needle: &str, replacement: &str) -> String {
    assert_eq!(
        source.matches(needle).count(),
        1,
        "expected template to contain {needle:?} once"
    );
    source.replacen(needle, replacement, 1)
}

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "plastic-creator-tutorial-{label}-{}-{id}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn join(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn decode_rgba(path: &Path) -> (u32, u32, Vec<u8>) {
    let mut decoder = png::Decoder::new(BufReader::new(fs::File::open(path).unwrap()));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buf).unwrap();
    buf.truncate(info.buffer_size());
    let rgba = match info.color_type {
        png::ColorType::Rgba => buf,
        png::ColorType::Rgb => buf
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|c| [c[0], c[1], c[2], 255])
            .collect(),
        png::ColorType::GrayscaleAlpha => buf
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|c| [c[0], c[0], c[0], c[1]])
            .collect(),
        png::ColorType::Grayscale => buf.into_iter().flat_map(|g| [g, g, g, 255]).collect(),
        other => panic!("{}: unsupported PNG color type {other:?}", path.display()),
    };
    (info.width, info.height, rgba)
}

fn has_visible_pixels(rgba: &[u8]) -> bool {
    rgba.as_chunks::<4>().0.iter().any(|px| px[3] > 0)
}

#[test]
fn tv_frame_glsl_validates_as_shader() {
    let repo = repo_root();
    let shader = ShaderItem {
        source: template_source(&repo, "tv-frame.glsl"),
        params: BTreeMap::new(),
        amount: 1.0,
        fade_in: 0.0,
        fade_out: 0.0,
        region: ShaderRegion::All,
        param_keys: Default::default(), layer: None,
    };
    validate_shader("tv-frame", &shader).unwrap();
}

#[test]
fn all_creator_tutorial_tsx_templates_pass_lint() {
    let repo = repo_root();
    for name in ["captions.tsx", "kinetic.tsx", "app-screen.tsx", "pip-cards.tsx"] {
        let source = template_source(&repo, name);
        let findings = lint_source_findings(&repo, &source).unwrap();
        assert!(findings.is_empty(), "{name} lint findings: {findings:?}");
    }
}

#[test]
fn kinetic_hblur_echo_and_config_guards_render_properly() {
    let repo = repo_root();
    if renderer_key(&repo).is_err() {
        eprintln!("skipping: code renderer prerequisites (Chromium) are missing");
        return;
    }
    let dir = TempDir::new("kinetic");
    let source = template_source(&repo, "kinetic.tsx");
    let mut renderer = CodeRenderer::spawn(&repo, &Cancel::new()).unwrap();

    renderer
        .open(&CodeClip {
            source: &source,
            width: 540,
            height: 960,
            fps: 24,
            assets: BTreeMap::new(),
        })
        .unwrap();

    let echo_path = dir.join("echo.png");
    renderer.frame(1.4583, &echo_path).unwrap();
    let (_, _, echo_rgba) = decode_rgba(&echo_path);
    assert!(
        has_visible_pixels(&echo_rgba),
        "echo ghost at 1.4583 s (frame 35 at 24 fps) must paint pixels"
    );

    let hblur_path = dir.join("hblur.png");
    renderer.frame(2.45, &hblur_path).unwrap();
    let (_, _, hblur_rgba) = decode_rgba(&hblur_path);

    let unblurred_source = replace_once(&source, "css = undefined;", "css = 'none';");
    renderer
        .open(&CodeClip {
            source: &unblurred_source,
            width: 540,
            height: 960,
            fps: 24,
            assets: BTreeMap::new(),
        })
        .unwrap();
    let no_hblur_path = dir.join("no-hblur.png");
    renderer.frame(2.45, &no_hblur_path).unwrap();
    let (_, _, no_hblur_rgba) = decode_rgba(&no_hblur_path);
    assert_ne!(
        hblur_rgba, no_hblur_rgba,
        "hblur SVG feGaussianBlur must change pixels compared to inline filter: none"
    );

    let without_fade = replace_once(&source, ", fadeOut: 0.17", "");
    let guarded_source = replace_once(&without_fade, "echo: [35 / 24]", "count: { to: 99, secs: 0 }");
    renderer
        .open(&CodeClip {
            source: &guarded_source,
            width: 540,
            height: 960,
            fps: 24,
            assets: BTreeMap::new(),
        })
        .unwrap();
    let count_path = dir.join("guard-count.png");
    renderer.frame(0.2, &count_path).unwrap();
    let (_, _, count_rgba) = decode_rgba(&count_path);
    assert!(has_visible_pixels(&count_rgba));

    let wordmark_path = dir.join("guard-wordmark.png");
    renderer.frame(3.8, &wordmark_path).unwrap();
    let (_, _, wordmark_rgba) = decode_rgba(&wordmark_path);
    assert!(has_visible_pixels(&wordmark_rgba));

    let expected_count_source = replace_once(&source, "'ALL OF THIS?'", "'99'");
    renderer
        .open(&CodeClip {
            source: &expected_count_source,
            width: 540,
            height: 960,
            fps: 24,
            assets: BTreeMap::new(),
        })
        .unwrap();
    let expected_count_path = dir.join("expected-count.png");
    renderer.frame(0.2, &expected_count_path).unwrap();
    let (_, _, expected_count_rgba) = decode_rgba(&expected_count_path);
    assert_eq!(
        count_rgba, expected_count_rgba,
        "zero-second count must render target value 99 rather than NaN"
    );
}

#[test]
fn pip_cards_centre_fan_card_paints_over_side_cards() {
    let repo = repo_root();
    if renderer_key(&repo).is_err() {
        eprintln!("skipping: code renderer prerequisites (Chromium) are missing");
        return;
    }
    let dir = TempDir::new("pip-cards");
    let source = template_source(&repo, "pip-cards.tsx");
    let mut renderer = CodeRenderer::spawn(&repo, &Cancel::new()).unwrap();
    renderer
        .open(&CodeClip {
            source: &source,
            width: 1080,
            height: 1920,
            fps: 24,
            assets: BTreeMap::new(),
        })
        .unwrap();

    let frame_path = dir.join("fan.png");
    renderer.frame(4.5, &frame_path).unwrap();
    let (width, height, rgba) = decode_rgba(&frame_path);
    assert_eq!((width, height), (1080, 1920));

    for (x, y) in [(421, 1172), (658, 1172)] {
        let i = (y * width as usize + x) * 4;
        let [r, g, b, a] = [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]];
        assert!(
            a == 255 && b > r && b > g,
            "expected blue fan-c card on top at ({x}, {y}), got rgba=({r}, {g}, {b}, {a})"
        );
    }
}

#[test]
fn app_screen_handles_null_push_and_zero_type_range() {
    let repo = repo_root();
    if renderer_key(&repo).is_err() {
        eprintln!("skipping: code renderer prerequisites (Chromium) are missing");
        return;
    }
    let dir = TempDir::new("app-screen");
    let source = template_source(&repo, "app-screen.tsx");
    let without_push = replace_once(
        &source,
        "push: { from: 4.0, to: 4.9, zoom: 1.7 },",
        "push: null,",
    );
    let modified = replace_once(&without_push, "type: [0.6, 2.0],", "type: [0, 0],");

    let mut renderer = CodeRenderer::spawn(&repo, &Cancel::new()).unwrap();
    renderer
        .open(&CodeClip {
            source: &modified,
            width: 540,
            height: 960,
            fps: 24,
            assets: BTreeMap::new(),
        })
        .unwrap();

    let start_path = dir.join("start.png");
    renderer.frame(0.0, &start_path).unwrap();
    let (w0, h0, _) = decode_rgba(&start_path);
    assert_eq!((w0, h0), (540, 960));

    let mid_path = dir.join("mid.png");
    renderer.frame(0.5, &mid_path).unwrap();
    let (w1, h1, mid_rgba) = decode_rgba(&mid_path);
    assert_eq!((w1, h1), (540, 960));
    assert!(has_visible_pixels(&mid_rgba));
}

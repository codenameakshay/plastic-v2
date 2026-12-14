use plastic_core::model::{
    Canvas, Content, Item, Look, Media, MediaKind, Project, Track, TrackKind,
};
use plastic_core::time::Time;
use plastic_media::code::{CodeClip, clip_key, frame_path};
use plastic_render::export::Frames;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

const WIDTH: u32 = 2;
const HEIGHT: u32 = 2;
const FPS: u32 = 60;

fn code_clip(source: &str) -> CodeClip<'_> {
    CodeClip {
        fps: FPS,
        source,
        width: WIDTH,
        height: HEIGHT,
        assets: BTreeMap::new(),
    }
}

fn unique_code_source() -> String {
    loop {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock is after Unix epoch")
            .as_nanos();
        let source = format!("export default () => '{nonce}-{}';", std::process::id());
        if !frame_path(&clip_key(&code_clip(&source)).unwrap(), Time::ZERO).exists() {
            return source;
        }
    }
}

fn project_dir() -> PathBuf {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock is after Unix epoch")
        .as_nanos();
    // Tests run in parallel threads; the counter keeps same-nanosecond fixtures apart.
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    std::env::temp_dir().join(format!(
        "plastic-preview-render-contract-{}-{n}-{nonce}",
        std::process::id()
    ))
}

fn project_with_code(source: String) -> Project {
    let mut media = BTreeMap::new();
    media.insert(
        "code-media".into(),
        Media {
            name: "code".into(),
            path: "unused.tsx".into(),
            kind: MediaKind::Code {
                source,
                width: WIDTH,
                height: HEIGHT,
                assets: BTreeMap::new(),
            },
        },
    );
    Project {
        id: "render-contract".into(),
        name: "Render contract".into(),
        canvas: Canvas {
            width: WIDTH,
            height: HEIGHT,
            fps: FPS,
            sample_rate: 48_000,
        },
        media,
        tracks: vec![Track {
            id: "video-track".into(),
            name: "Video".into(),
            kind: TrackKind::Video,
            visible: true,
            muted: false,
            locked: false,
            solo: false,
            unsupported: Default::default(),
            items: vec![Item {
                id: format!("code-clip-{}", project_dir().display()),
                name: "Code".into(),
                start: Time::ZERO,
                end: Time::from_millis(1000),
                content: Content::Code {
                    media: "code-media".into(),
                    src_in: Time::ZERO,
                    look: Look::default(),
                },
                unsupported: BTreeMap::new(),
                hidden: Default::default(),
                z_index: Default::default(),
            }],
        }],
        provenance: None,
        markers: vec![],
    }
}

#[test]
fn missing_code_frame_fails_by_default_and_can_be_skipped_as_opaque_black() {
    let source = unique_code_source();
    let project = project_with_code(source.clone());
    let mut frames = Frames::new(
        std::sync::Arc::new(project.clone()),
        &project_dir(),
        WIDTH,
        HEIGHT,
    )
    .expect("create GPU-backed frames");
    assert!(
        !frames.skip_missing_code,
        "missing code frames must be strict by default"
    );

    frames
        .use_code_renderer(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
        .expect("code renderer context");
    assert_eq!(
        clip_key(&frames.code_clip("code-media").expect("code clip")).unwrap(),
        clip_key(&code_clip(&source)).unwrap(),
        "uniqueness probe must hash the same fps as the rendered project"
    );
    let key = frames
        .code_key("code-media")
        .expect("derive code cache key");
    let missing_frame = frame_path(&key, Time::ZERO);
    assert!(
        !missing_frame.exists(),
        "nonce should select an uncached code frame"
    );
    let error = frames
        .render(0)
        .expect_err("strict render must reject an absent code frame")
        .to_string();
    assert!(
        error.contains(&missing_frame.display().to_string()),
        "expected error to name the missing code frame, got: {error}"
    );

    frames.skip_missing_code = true;
    assert_eq!(
        frames
            .render(0)
            .expect("preview render skips uncached code frame"),
        &[0, 0, 0, 255].repeat((WIDTH * HEIGHT) as usize)
    );
}

#[test]
fn skipping_missing_code_does_not_hide_missing_image_errors() {
    let missing_image = project_dir().join("absent.png");
    let mut media = BTreeMap::new();
    media.insert(
        "image-media".into(),
        Media {
            name: "missing image".into(),
            path: missing_image.clone(),
            kind: MediaKind::Image {
                width: WIDTH,
                height: HEIGHT,
            },
        },
    );
    let project = Project {
        id: "render-contract-image".into(),
        name: "Render contract image".into(),
        canvas: Canvas {
            width: WIDTH,
            height: HEIGHT,
            fps: FPS,
            sample_rate: 48_000,
        },
        media,
        tracks: vec![Track {
            id: "video-track".into(),
            name: "Video".into(),
            kind: TrackKind::Video,
            visible: true,
            muted: false,
            locked: false,
            solo: false,
            unsupported: Default::default(),
            items: vec![Item {
                id: "image-clip".into(),
                name: "Image".into(),
                start: Time::ZERO,
                end: Time::from_millis(1000),
                content: Content::Image {
                    media: "image-media".into(),
                    look: Look::default(),
                },
                unsupported: BTreeMap::new(),
                hidden: Default::default(),
                z_index: Default::default(),
            }],
        }],
        provenance: None,
        markers: vec![],
    };
    let mut frames = Frames::new(
        std::sync::Arc::new(project.clone()),
        &project_dir(),
        WIDTH,
        HEIGHT,
    )
    .expect("create GPU-backed frames");
    frames.skip_missing_code = true;

    let error = frames
        .render(0)
        .expect_err("missing image must still fail")
        .to_string();
    assert!(
        error.contains(&missing_image.display().to_string()),
        "expected error to name the missing image, got: {error}"
    );
}

#[test]
#[ignore = "opens a native macOS window for the ten-second smoke run"]
fn smoke_errors_exit_with_failure_status() {
    let dir = project_dir();
    let mut project = project_with_code(unique_code_source());
    let media = project.media.get_mut("code-media").expect("code media");
    media.kind = MediaKind::Image {
        width: WIDTH,
        height: HEIGHT,
    };
    media.path = "missing.png".into();
    project.tracks[0].items[0].content = Content::Image {
        media: "code-media".into(),
        look: Look::default(),
    };
    project.save(&dir).expect("save temporary smoke fixture");

    let output = std::process::Command::new(env!("CARGO_BIN_EXE_plastic-preview"))
        .arg(&dir)
        .arg("--smoke")
        .output()
        .expect("run preview smoke");
    let stdout = String::from_utf8(output.stdout).expect("UTF-8 smoke report");
    assert_eq!(
        output.status.code(),
        Some(1),
        "smoke reported success: {stdout}"
    );
    assert!(
        stdout.contains("\"frames_rendered\":0"),
        "unexpected smoke report: {stdout}"
    );
    assert!(
        stdout.contains("\"last_frame\":null"),
        "unexpected smoke report: {stdout}"
    );
    assert!(
        stdout.contains("\"error\":\"decode "),
        "unexpected smoke report: {stdout}"
    );
}

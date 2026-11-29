#[path = "../../../parity/contracts/support.rs"]
mod support;
use plastic_core::model::{Content, Media, MediaKind, Project, Track, TrackKind};
use plastic_core::time::Time;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::Command;
use support::{Fixture, Scratch};

#[test]
fn look_recovers_only_the_failing_graphic_at_its_failed_frame() {
    if std::env::var_os("PLASTIC_R2_LOOK_CHILD").is_none() {
        let root = Scratch::new();
        let real_browser = plastic_media::code::chrome_path();
        let cache = root.0.join("managed");
        let arch = if cfg!(target_arch = "aarch64") {
            "arm64"
        } else {
            "x64"
        };
        let browser = cache.join(format!(
            "chromium_headless_shell-1255/chrome-headless-shell-mac-{arch}/chrome-headless-shell"
        ));
        let stamp = root.0.join("browser-launches");
        fs::create_dir_all(browser.parent().unwrap()).unwrap();
        fs::write(&browser, "#!/bin/sh\nprintf 'launched\\n' >> \"$LOOK_BROWSER_STAMP\"\nexec \"$LOOK_REAL_BROWSER\" \"$@\"").unwrap();
        fs::set_permissions(&browser, fs::Permissions::from_mode(0o700)).unwrap();
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "look_recovers_only_the_failing_graphic_at_its_failed_frame",
                "--nocapture",
            ])
            .env("PLASTIC_R2_LOOK_CHILD", "1")
            .env("HOME", &root.0)
            .env("TMPDIR", &root.0)
            .env("PLASTIC_PARITY_TMP", &root.0)
            .env("PLASTIC_CODE_CACHE", root.0.join("cache"))
            .env_remove("PLASTIC_CHROME")
            .env("PLAYWRIGHT_BROWSERS_PATH", &cache)
            .env("LOOK_REAL_BROWSER", &real_browser)
            .env("LOOK_BROWSER_STAMP", &stamp)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:#?}");
        assert!(fs::read_to_string(stamp).unwrap().contains("launched"));
        return;
    }
    let f = Fixture::new();
    let mut project = Project::load(&f.project).unwrap();
    let mut graphic = project.tracks[0].items[0].clone();
    graphic.start = Time::ZERO;
    graphic.end = Time::from_millis(1000);
    for (id, source) in [
        (
            "bad",
            r#"export default function Graphic({time}) {
          if (time > 0.2) throw new Error("broken-at-middle");
          return <div style={{width:"100%",height:"100%",background:"yellow"}}/>;
        }"#,
        ),
        (
            "good",
            r#"export default function Graphic({time}) {
          return <div style={{width:"100%",height:"100%",background:"cyan"}} data-time={time}/>;
        }"#,
        ),
    ] {
        project.media.insert(
            id.into(),
            Media {
                name: format!("{id} graphic"),
                path: PathBuf::new(),
                kind: MediaKind::Code {
                    source: source.into(),
                    width: 80,
                    height: 48,
                    assets: Default::default(),
                },
            },
        );
        let mut item = graphic.clone();
        item.id = id.into();
        item.name = id.into();
        item.content = Content::Code {
            media: id.into(),
            src_in: Time::ZERO,
            look: Default::default(),
        };
        item.z_index = if id == "bad" { 2.0 } else { 1.0 };
        project.tracks.insert(
            0,
            Track {
                id: format!("{id}-track"),
                name: id.into(),
                kind: TrackKind::Video,
                items: vec![item],
                visible: true,
                muted: false,
                locked: false,
                solo: false,
                unsupported: Default::default(),
            },
        );
    }
    let (w, h) = (project.canvas.width, project.canvas.height);
    project.save(&f.project).unwrap();
    let saved = std::fs::read(f.project.join("project.json")).unwrap();
    let cli = f
        .command()
        .env_remove("PLASTIC_CHROME")
        .args(["--json", "look"])
        .arg(&f.project)
        .args(["--at", "0,0.5,0.1", "--compare", "--stats", "--out", "look"])
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&cli.stderr).into_owned();
    let report = support::parse_json(&support::passed(cli));
    assert_eq!(report["frames"][0]["warnings"], serde_json::json!([]));
    let failed = &report["frames"][1];
    assert_eq!(failed["warnings"].as_array().unwrap().len(), 1, "{stderr}");
    assert_eq!(failed["warnings"][0]["item"], "bad");
    assert!(stderr.contains("look 0.500s: skipped graphic bad graphic (bad)"));
    assert!(stderr.contains("broken-at-middle"));
    assert!(failed["stats"].is_object());
    assert!(failed["before_stats"].is_object());
    let center = |value: &serde_json::Value| {
        let (width, height, bytes) =
            support::png_pixels(&std::fs::read(f.path(value.as_str().unwrap())).unwrap());
        assert_eq!((width, height), (w, h));
        let index = ((h / 2 * w + w / 2) * 4) as usize;
        [
            bytes[index],
            bytes[index + 1],
            bytes[index + 2],
            bytes[index + 3],
        ]
    };
    assert_eq!(
        std::fs::read(f.project.join("project.json")).unwrap(),
        saved
    );
    let restored = &report["frames"][2];
    assert_eq!(restored["warnings"], serde_json::json!([]));
    for field in ["frame", "before"] {
        assert_eq!(
            center(&report["frames"][0][field]),
            [255, 255, 0, 255],
            "the graphic draws before it fails"
        );
        assert_eq!(
            center(&restored[field]),
            [255, 255, 0, 255],
            "the graphic returns on a frame it can draw"
        );
        assert_eq!(
            center(&failed[field]),
            [0, 255, 255, 255],
            "only the working layer draws at the failure"
        );
    }
}

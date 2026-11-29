use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
};

use plastic_core::{
    color::LutStage,
    grade::{distance, measure},
    model::*,
    time::Time,
    tsx,
};
use plastic_render::{color_match, export::Frames};

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        // Tests run in parallel threads; the counter keeps same-nanosecond fixtures apart.
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "plastic-color-match-{}-{n}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const W: u32 = 160;
const H: u32 = 90;

fn chart(dark: bool, phase: u32) -> Vec<u8> {
    (0..H)
        .flat_map(|y| {
            (0..W).flat_map(move |x| {
                let v = 24 + ((x + phase * 13) % W) * 145 / W;
                let rgb = [v + y / 7, v + y / 9, v + y / 11];
                rgb.map(|c| if dark { (c * 2 / 3) as u8 } else { c as u8 })
            })
        })
        .collect()
}

fn ppm(path: &Path, pixels: &[u8]) {
    let mut bytes = format!("P6\n{W} {H}\n255\n").into_bytes();
    bytes.extend(pixels);
    fs::write(path, bytes).unwrap();
}

fn fixture(dir: &Path) -> Project {
    for i in 0..25 {
        ppm(&dir.join(format!("dark-{i:02}.ppm")), &chart(true, i));
    }
    ppm(&dir.join("ref.ppm"), &chart(false, 19));
    let out = Command::new("ffmpeg")
        .current_dir(dir)
        .args([
            "-nostdin",
            "-v",
            "error",
            "-framerate",
            "10",
            "-i",
            "dark-%02d.ppm",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "dark.mp4",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    Project {
        id: "test".into(),
        name: "Color match".into(),
        canvas: Canvas {
            width: W,
            height: H,
            fps: 10,
            sample_rate: 48000,
        },
        media: BTreeMap::from([
            (
                "dark".into(),
                Media {
                    name: "dark.mp4".into(),
                    path: "dark.mp4".into(),
                    kind: MediaKind::Video {
                        width: W,
                        height: H,
                        duration: Time::from_millis(2500),
                        has_audio: false,
                    },
                },
            ),
            (
                "ref".into(),
                Media {
                    name: "ref.ppm".into(),
                    path: "ref.ppm".into(),
                    kind: MediaKind::Image {
                        width: W,
                        height: H,
                    },
                },
            ),
        ]),
        tracks: vec![],
        provenance: None,
        markers: vec![],
    }
}

fn apply(p: &Project, dir: &Path, source: &str) -> tsx::Applied {
    tsx::apply_with_grade_match(None, p, source, dir, true, |candidate, id, request| {
        color_match::resolve(candidate, dir, id, request)
    })
    .unwrap()
}

fn render(p: &Project, dir: &Path, k: u64) -> Vec<u8> {
    Frames::new(Arc::new(p.clone()), dir, W, H)
        .unwrap()
        .render(k)
        .unwrap()
        .to_vec()
}

fn assert_improvement(before: &Project, after: &Project, dir: &Path) {
    let reference = measure(&render(before, dir, 32), W, H);
    // Frame 19 is not in the five training samples (2, 7, 12, 17, 22).
    let before = distance(&measure(&render(before, dir, 19), W, H), &reference);
    let after = distance(&measure(&render(after, dir, 19), W, H), &reference);
    eprintln!("held-out color distance {before:.5} -> {after:.5}");
    assert!(
        after < before * 0.65,
        "held-out color distance {before:.5} -> {after:.5}"
    );
}

const CLIPS: &str = r#"<track id="video" kind="video">
  <clip id="dark-shot" src="dark" start={0} end={2.5} />
  <image id="still" src="ref" start={3} end={4} />
</track>"#;

#[test]
fn clip_match_still_checks_without_writing_then_saves_editable_grade() {
    let scratch = Scratch::new();
    let dir = &scratch.0;
    let base = fixture(dir);
    let grade = r#"colorGrade={{ lut: {preset: "warm", stage: "input", intensity: 0.15} }}"#;
    let source = format!(
        "<timeline>{}</timeline>",
        CLIPS.replace("end={2.5}", &format!("end={{2.5}} {grade}"))
    );
    let before = tsx::apply(None, &base, &source, dir, true).unwrap().project;
    before.save(dir).unwrap();
    let saved = fs::read(dir.join("project.json")).unwrap();
    let matching = source.replace(
        "0.15} }}",
        r#"0.15}, match: {reference: "./ref.ppm", at: 0, strength: 0.95} }}"#,
    );
    let checked = apply(&before, dir, &matching);
    assert_eq!(fs::read(dir.join("project.json")).unwrap(), saved);
    assert_eq!(checked.matched[0].item, "dark-shot");
    assert!(checked.matched[0].distance_after < checked.matched[0].distance_before);

    let applied = apply(&before, dir, &matching).project;
    applied.save(dir).unwrap();
    let reopened = Project::load(dir).unwrap();
    let Content::Video { look, .. } = &reopened.tracks[0].items[0].content else {
        panic!("clip missing");
    };
    assert_eq!(
        look.color.lut.as_ref().map(|l| (&l.stage, l.intensity)),
        Some((&LutStage::Input, 0.15))
    );
    assert_eq!(look.color.curves.as_ref().unwrap().master.len(), 9);
    let printed = tsx::print(&reopened, "test");
    assert!(!printed.contains("match:"));
    assert_eq!(
        tsx::apply(None, &reopened, printed, dir, true)
            .unwrap()
            .project,
        reopened
    );
    assert_improvement(&before, &reopened, dir);
}

#[test]
fn adjustment_match_uses_graded_timeline_frame_and_round_trips() {
    let scratch = Scratch::new();
    let dir = &scratch.0;
    let base = fixture(dir);
    let source = format!(
        r#"<timeline>
<track id="color" kind="adjustment"><adjustment id="grade" start={{0}} end={{2.5}} /></track>
{CLIPS}
</timeline>"#
    )
    .replace("end={4}", "end={4} colorGrading={{ exposure: 0.1 }}");
    let before = tsx::apply(None, &base, &source, dir, true).unwrap().project;
    // 3.99 is still in the last displayed frame (3.9 at 10 fps).
    let matching = source.replace(
        r#"id="grade""#,
        r#"id="grade" colorGrade={{ match: {frame: 3.99} }}"#,
    );
    let applied = apply(&before, dir, &matching);
    assert_eq!(applied.ops, ["updateItem grade"]);
    assert_eq!(applied.matched[0].item, "grade");
    let Content::Adjustment { grade, .. } = &applied.project.tracks[0].items[0].content else {
        panic!("adjustment missing");
    };
    assert_eq!(grade.curves.as_ref().unwrap().master.len(), 9);
    let printed = tsx::print(&applied.project, "test");
    assert_eq!(
        tsx::apply(None, &applied.project, printed, dir, true)
            .unwrap()
            .project,
        applied.project
    );
    assert_eq!(render(&before, dir, 32), render(&applied.project, dir, 32));
    assert_improvement(&before, &applied.project, dir);
}

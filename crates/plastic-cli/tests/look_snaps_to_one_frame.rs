//! `look` at a time between frames draws video and code graphics from the one frame an export shows there.
#[path = "../../../parity/contracts/support.rs"]
mod support;
use plastic_core::model::{Content, Media, MediaKind, Project, Track, TrackKind};
use plastic_core::time::Time;
use std::path::PathBuf;
use support::Fixture;

#[test]
fn look_between_frames_shows_the_frame_an_export_shows() {
    let f = Fixture::new();
    let mut project = Project::load(&f.project).unwrap();
    assert_eq!(project.canvas.fps, 24);
    // The test video counts frames on screen; this graphic moves 10 px every frame.
    let source = r#"export default function Graphic({time}) {
      return <div style={{position:"absolute",left:Math.round(time*240),top:0,width:20,height:20,background:"red"}}/>;
    }"#;
    project.media.insert("g".into(), Media {
        name: "mover".into(), path: PathBuf::new(),
        kind: MediaKind::Code { source: source.into(), width: 160, height: 90, assets: Default::default() },
    });
    let mut item = project.tracks[0].items[0].clone();
    item.id = "g".into();
    item.name = "g".into();
    item.start = Time::ZERO;
    item.end = Time::from_millis(2000);
    item.content = Content::Code { media: "g".into(), src_in: Time::ZERO, look: Default::default() };
    project.tracks.insert(0, Track {
        id: "g-track".into(), name: "g".into(), kind: TrackKind::Video, items: vec![item],
        visible: true, muted: false, locked: false, solo: false, unsupported: Default::default(),
    });
    project.save(&f.project).unwrap();

    // Frame 12 is 0.5 s; frame 13 starts at 0.541666 s.
    let cli = f.command().args(["--json", "look"]).arg(&f.project)
        .args(["--fresh", "--at", "0.5,0.52,0.5416,0.5417", "--out", "look"]).output().unwrap();
    let report = support::parse_json(&support::passed(cli));
    let frames = report["frames"].as_array().unwrap();
    let bytes = |i: usize| std::fs::read(f.path(frames[i]["frame"].as_str().unwrap())).unwrap();
    assert_eq!(bytes(0), bytes(1), "0.52 s is still frame 12");
    assert_eq!(bytes(0), bytes(2), "0.5416 s is still frame 12");
    assert_ne!(bytes(0), bytes(3), "0.5417 s is frame 13");
    assert_eq!(frames[1]["frame_time"], 0.5);
    assert!((frames[3]["frame_time"].as_f64().unwrap() - 13.0 / 24.0).abs() < 1e-9);
}

#[test]
fn look_compare_and_against_sheets_label_the_snapped_frame_time() {
    let f = Fixture::new();
    let run_look = |args: &[&str]| {
        let out = f.command().args(["--json", "look"]).arg(&f.project).args(args).output().unwrap();
        support::parse_json(&support::passed(out))
    };

    let c50 = run_look(&["--fresh", "--at", "0.5", "--compare", "--out", "cmp50", "--sheet", "c50.png"]);
    let c54 = run_look(&["--fresh", "--at", "0.54", "--compare", "--out", "cmp54", "--sheet", "c54.png"]);
    assert_eq!(c50["frames"][0]["frame_time"], 0.5);
    assert_eq!(c54["frames"][0]["frame_time"], 0.5);
    let c50_px = support::png_pixels(&std::fs::read(f.path("c50.png")).unwrap());
    let c54_px = support::png_pixels(&std::fs::read(f.path("c54.png")).unwrap());
    assert_eq!(c50_px, c54_px, "0.54s snaps to 0.50s so compare sheet labels must match 0.50s");

    let ref_path = f.path("still.png");
    let ref_str = ref_path.to_str().unwrap();
    let a50 = run_look(&["--fresh", "--at", "0.5", "--against", ref_str, "--out", "ag50", "--sheet", "a50.png"]);
    let a54 = run_look(&["--fresh", "--at", "0.54", "--against", ref_str, "--out", "ag54", "--sheet", "a54.png"]);
    assert_eq!(a54["frames"][0]["frame_time"], 0.5);
    assert_eq!(a54["frames"][0]["against"]["time"], 0.5);
    assert_eq!(a50["frames"][0]["against"]["time"], 0.5);
    let a50_px = support::png_pixels(&std::fs::read(f.path("a50.png")).unwrap());
    let a54_px = support::png_pixels(&std::fs::read(f.path("a54.png")).unwrap());
    assert_eq!(a50_px, a54_px, "0.54s snaps to 0.50s so against sheet labels must match 0.50s");

    let a_jpg = run_look(&["--fresh", "--at", "0.54", "--against", ref_str, "--out", "agjpg", "--sheet", "a.jpg"]);
    assert_eq!(a_jpg["frames"][0]["frame_time"], 0.5);
    assert!(f.path("a.jpg").metadata().is_ok_and(|m| m.len() > 0));
}

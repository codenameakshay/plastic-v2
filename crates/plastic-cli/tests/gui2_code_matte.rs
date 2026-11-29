#![cfg(target_os = "macos")]

#[path = "../../../parity/contracts/support.rs"]
mod support;

use std::path::Path;
use std::process::Command;
use support::{Fixture, passed, repo, run};

const FRAME_BYTES: usize = 320 * 180 * 3;

fn decoded_pixels(video: &Path, first_only: bool) -> Vec<u8> {
    let mut cmd = Command::new("ffmpeg");
    cmd.args(["-nostdin", "-v", "error", "-i"]).arg(video);
    if first_only {
        cmd.args(["-frames:v", "1"]);
    }
    let frame = run(
        cmd.args(["-an", "-threads", "1", "-pix_fmt", "rgb24", "-f", "rawvideo", "-"]),
        None,
    );
    assert!(frame.status.success(), "{:?}", frame.stderr);
    assert!(!frame.stdout.is_empty() && frame.stdout.len().is_multiple_of(FRAME_BYTES));
    frame.stdout
}

fn pixel_pair(bytes: &[u8]) -> [[u8; 3]; 2] {
    [(150, 95), (55, 90)].map(|(x, y)| {
        let offset = (y * 320 + x) * 3;
        bytes[offset..offset + 3].try_into().unwrap()
    })
}

#[test]
fn render_automatically_composites_code_behind_the_person() {
    let mut f = Fixture::new();
    let doc = include_str!("../../../skills/plastic/commands/code.md");
    let tsx = doc
        .split_once("```jsx behind.tsx\n")
        .unwrap()
        .1
        .split_once("```")
        .unwrap()
        .0;
    f.write("behind.tsx", tsx);
    passed(run(
        Command::new("ffmpeg")
            .args([
                "-nostdin",
                "-v",
                "error",
                "-loop",
                "1",
                "-framerate",
                "24",
                "-i",
            ])
            .arg(repo().join("crates/plastic-render/tests/fixtures/source-matte-person.png"))
            .args(["-t", "1", "-threads", "1", "-pix_fmt", "yuv420p"])
            .arg(f.path("interview.mp4")),
        None,
    ));
    f.project = f.path("occlusion.plastic");
    f.json(&["new", "interview.mp4", "--out", "$project"]);
    let pristine = pixel_pair(&decoded_pixels(&f.path("interview.mp4"), true));
    assert_eq!(
        f.json(&["source", "apply", "$project", "behind.tsx"])["applied"],
        true
    );

    let before = f.source();
    let fallback = f.json(&[
        "render",
        "$project",
        "--no-mattes",
        "--from",
        "0.5",
        "--to",
        "0.6",
        "--out",
        "front.mp4",
    ]);
    assert!(fallback["mattes"].as_array().unwrap().is_empty());
    assert_eq!(f.source(), before, "--no-mattes modified the unprepared project");
    let front = pixel_pair(&decoded_pixels(&f.path("front.mp4"), true));
    let green = |[r, g, b]: [u8; 3]| r < 20 && g > 230 && b < 20;
    assert!(
        front.into_iter().all(green),
        "the unprepared graphic must cover both regions: {front:?}"
    );

    // No prior `mattes` command or prepared cache. The export must discover,
    // prepare and use the person mask itself.
    let report = f.json(&[
        "render",
        "$project",
        "--from",
        "0.5",
        "--to",
        "0.6",
        "--out",
        "behind.mp4",
    ]);
    let [matte] = report["mattes"].as_array().unwrap().as_slice() else {
        panic!("expected a prepared subject matte: {report}")
    };
    assert_eq!(matte["for"], "band");
    let automatic = decoded_pixels(&f.path("behind.mp4"), false);
    let [face, background] = pixel_pair(&automatic);
    assert!(
        green(background),
        "band should stay visible away from the person: {background:?}"
    );
    assert!(!green(face), "band still covers the face: {face:?}");
    assert!(
        face.into_iter()
            .zip(pristine[0])
            .all(|(a, b)| a.abs_diff(b) <= 18),
        "the foreground should be the original face: {face:?}, {:?}",
        pristine[0]
    );

    // Start again from the same unprepared edit, not the project render just
    // modified. --no-mattes skips implicit preparation but uses saved masks.
    f.project = f.path("explicit.plastic");
    f.json(&["new", "interview.mp4", "--out", "$project"]);
    assert_eq!(f.json(&["source", "apply", "$project", "behind.tsx"])["applied"], true);
    f.json(&["mattes", "$project"]);
    let explicit = f.json(&[
        "render", "$project", "--no-mattes", "--from", "0.5", "--to", "0.6",
        "--out", "explicit.mp4",
    ]);
    assert!(explicit["mattes"].as_array().unwrap().is_empty());
    let prepared = decoded_pixels(&f.path("explicit.mp4"), false);
    assert!(automatic == prepared, "automatic and explicit preparation produced different decoded frames");
}

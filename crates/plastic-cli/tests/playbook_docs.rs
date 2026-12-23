//! Every timeline in the creative guides applies without a warning about a dead setting and draws a picture.
use std::path::Path;
use std::process::{Command, Output};

fn plastic(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_plastic")).args(args).current_dir(dir).output().unwrap()
}

fn text(output: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr))
}

/// The `tsx` blocks of a guide. A lone item is placed on a track of its own.
fn timelines(guide: &str) -> Vec<String> {
    let mut out = Vec::new();
    for block in guide.split("\n```tsx").skip(1) {
        let body = block.split_once('\n').unwrap().1.split("\n```").next().unwrap();
        if body.starts_with("<timeline") {
            out.push(body.to_owned());
        } else if body.starts_with("<clip src=\"./") || body.starts_with("<clip id=\"shot\"") || body.starts_with("<shader start") {
            out.push(format!("<timeline aspect=\"16:9\"><track id=\"top\" kind=\"video\">{body}</track>\
                <track id=\"under\" kind=\"video\"><clip src=\"./a.mp4\" start={{0}} end={{2}} in={{0}} out={{2}} muted /></track></timeline>"));
        }
    }
    out
}

#[test]
fn creative_guides_hold_timelines_that_apply_and_draw() {
    let dir = std::env::temp_dir().join(format!("plastic-playbook-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (name, source) in [("a.mp4", "testsrc2=s=320x180:r=30:d=6"), ("b.mp4", "smptebars=s=320x180:r=30:d=6"), ("still.png", "testsrc2=s=320x180:d=1")] {
        let mut ffmpeg = Command::new("ffmpeg");
        ffmpeg.args(["-nostdin", "-v", "error", "-y", "-f", "lavfi", "-i", source]);
        if name.ends_with("png") { ffmpeg.args(["-frames:v", "1"]); }
        assert!(ffmpeg.arg(dir.join(name)).status().unwrap().success());
    }
    let skill = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../skills/plastic");
    let mut checked = 0;
    for (guide, least) in [("techniques/edit-playbook.md", 12), ("techniques/editing-principles.md", 4), ("commands/keyframes.md", 2), ("commands/transitions.md", 1), ("commands/effects.md", 2), ("commands/shader.md", 2), ("techniques/shaders-presets.md", 1)] {
        let found = timelines(&std::fs::read_to_string(skill.join(guide)).unwrap());
        assert!(found.len() >= least, "{guide}: {} timelines", found.len());
        for (n, timeline) in found.iter().enumerate() {
            let project = format!("p{checked}.plastic");
            assert!(plastic(&dir, &["project", "create", "p", "--out", &project, "--width", "640", "--height", "360"]).status.success());
            std::fs::write(dir.join("t.tsx"), timeline).unwrap();
            let applied = plastic(&dir, &["source", "apply", &project, "t.tsx", "--json"]);
            let reply = text(&applied);
            assert!(applied.status.success(), "{guide} timeline {n}: {reply}");
            let reply: serde_json::Value = serde_json::from_slice(&applied.stdout).unwrap();
            assert_eq!(reply["unrendered"], serde_json::json!([]), "{guide} timeline {n}");
            for diagnostic in reply["diagnostics"].as_array().unwrap() {
                let message = diagnostic["message"].as_str().unwrap();
                assert!(message.starts_with("shader-controls"), "{guide} timeline {n}: {message}");
            }
            let look = plastic(&dir, &["look", &project, "--fresh", "--at", "0.4", "--width", "160", "--stats", "--json", "--out", "frames"]);
            assert!(look.status.success(), "{guide} timeline {n}: {}", text(&look));
            let look: serde_json::Value = serde_json::from_slice(&look.stdout).unwrap();
            assert!(look["frames"][0]["stats"]["exposure"]["mean"].as_f64().unwrap() > 0.02, "{guide} timeline {n} draws black");
            checked += 1;
        }
    }
    std::fs::remove_dir_all(dir).unwrap();
}

mod n1_support;
#[path = "../../../parity/contracts/support.rs"]
mod support;

use n1_support::mcp_json;
use serde_json::json;
use std::{collections::BTreeMap, fs};
use support::{Fixture, passed};

#[test]
fn verify_timeline_distinguishes_clipped_and_off_canvas_text() {
    let f = Fixture::new();
    f.json(&["project", "create", "Canvas", "--out", "canvas.plastic"]);
    let project = f.path("canvas.plastic");
    let project_arg = project.to_str().unwrap();
    f.json(&["media", "add", project_arg, "clip.mp4", "--id", "source"]);
    passed(f.output(&["--json", "source", "apply", project_arg, "-"], Some(r#"
<timeline>
  <track id="titles">
    <text id="safe-title" start={0} end={0.5} textContent="In frame" />
    <text id="far-title" start={0.5} end={1} textContent="Entirely off" transform={{x:5000}} />
    <text id="edge-title" start={1} end={1.5} textContent="Clipped title" transform={{x:960}} />
  </track>
  <track id="captions" kind="caption">
    <caption id="edge-caption" start={1.5} end={2} captionText="Clipped caption" captionPosition="center" transform={{x:960}} />
    <caption id="safe-caption" start={2} end={3} captionText="In frame" captionPosition="center" />
  </track>
  <track id="picture">
    <clip id="base" src="source" start={0} end={3} />
  </track>
</timeline>
"#)));
    let before = fs::read(project.join("project.json")).unwrap();
    let result = mcp_json(&f, "verify_timeline", json!({"project":project}));
    let findings = result["findings"].as_array().unwrap();
    let clipping = findings
        .iter()
        .filter(|row| row["message"].as_str().unwrap().ends_with(" the canvas"))
        .map(|row| {
            (
                row["item"].as_str().unwrap(),
                row["message"].as_str().unwrap(),
            )
        })
        .collect::<BTreeMap<_, _>>();
    assert_eq!(
        clipping,
        BTreeMap::from([
            (
                "edge-caption",
                "caption edge-caption extends beyond the canvas"
            ),
            ("edge-title", "text edge-title extends beyond the canvas"),
            ("far-title", "text far-title is outside the canvas"),
        ]),
        "{result}"
    );
    assert_eq!(fs::read(project.join("project.json")).unwrap(), before);
}

#[test]
fn title_collision_adds_one_warning_to_cli_and_mcp_json() {
    let f = Fixture::new();
    let project = f.project.to_str().unwrap();
    let separated = r#"
<timeline aspect="16:9">
  <track id="titles">
    <text id="center" start={0} end={2} textContent="Center title" fontSize={72} />
    <text id="off-canvas" start={2} end={3} textContent="Off canvas" transform={{x:5000}} />
  </track>
  <track id="overlay">
    <text id="overlay-title" start={0.5} end={1.5} textContent="Overlay title" fontSize={72} transform={{y:240}} />
  </track>
  <track id="picture"><clip id="base" src="source" start={0} end={3} /></track>
</timeline>
"#;
    let verify = |timeline: &str| {
        passed(f.output(&["--json", "source", "apply", project, "-"], Some(timeline)));
        let manifest = fs::read(f.project.join("project.json")).unwrap();
        let cli = f.json(&["verify", project]);
        let mcp = mcp_json(&f, "verify_timeline", json!({"project":project}));
        assert_eq!(mcp, cli);
        assert_eq!(fs::read(f.project.join("project.json")).unwrap(), manifest);
        cli
    };
    let baseline = verify(separated);
    assert_eq!(baseline["ok"], true);
    assert_eq!(baseline["warnings"], 1);
    assert_eq!(baseline["findings"][0]["item"], "off-canvas");
    let colliding = verify(&separated.replace("y:240", "y:0"));
    let finding = &colliding["findings"][1];
    assert_eq!(finding["item"], "overlay-title");
    assert_eq!(finding["severity"], "warning");
    assert!(
        finding["message"]
            .as_str()
            .unwrap()
            .contains("collides with center in the canvas")
    );
    assert_eq!(colliding["issues"][1]["description"], finding["message"]);
    assert_eq!(colliding["issues"][1]["itemIds"], json!(["overlay-title"]));
    assert_eq!(colliding["warnings"], 2);

    let mut previous_shape = colliding;
    previous_shape["findings"].as_array_mut().unwrap().remove(1);
    previous_shape["issues"].as_array_mut().unwrap().remove(1);
    previous_shape["warnings"] = baseline["warnings"].clone();
    previous_shape["revision"] = baseline["revision"].clone();
    assert_eq!(previous_shape, baseline);
}

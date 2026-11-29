mod n1_support;
#[path = "../../../parity/contracts/support.rs"]
mod support;

use n1_support::mcp_json;
use plastic_core::model::{Content, Project};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use support::Fixture;

#[test]
fn premiere_cli_and_mcp_save_the_selected_timeline_and_report_skipped_items() {
    let f = Fixture::new();
    let xml = include_str!("fixtures/premiere-linked-edit.xml").replace(
        "</PremiereData>",
        concat!(
            "<Sequence ObjectUID=\"alternative\"><Name>Alternate edit</Name>",
            "<TrackGroups><TrackGroup><Second ObjectRef=\"99\"/></TrackGroup>",
            "</TrackGroups></Sequence></PremiereData>"
        ),
    );
    f.write("linked.prproj", &xml);
    fs::create_dir(f.path("media")).unwrap();
    fs::copy(f.path("clip.mp4"), f.path("media/linked.mov")).unwrap();

    let ambiguous = f.output(
        &[
            "project",
            "import-premiere",
            "linked.prproj",
            "--out",
            "ambiguous.plastic",
        ],
        None,
    );
    let reason = String::from_utf8_lossy(&ambiguous.stderr);
    assert!(
        !ambiguous.status.success()
            && reason.contains("Main Edit")
            && reason.contains("Alternate edit"),
        "{ambiguous:?}"
    );
    assert!(!f.path("ambiguous.plastic").exists());

    let cli = f.json(&[
        "project",
        "import-premiere",
        "linked.prproj",
        "--sequence",
        "Main Edit",
        "--out",
        "cli.plastic",
    ]);
    let mcp = mcp_json(
        &f,
        "import_premiere",
        json!({
            "file":f.path("linked.prproj"), "sequence":"primary", "out":f.path("tool.plastic"),
        }),
    );
    let check = |result: &Value, path: &Path| {
        assert_eq!(result["sequence"], "primary");
        assert_eq!(result["items"], 2);
        let issues = result["issues"].as_array().unwrap();
        assert!(issues.iter().any(|i| i["item"] == "Picture shot"
            && i["detail"] == "unsupported effect AE.ADBE Unported"
            && i["skipped"] == false));
        assert!(
            issues
                .iter()
                .any(|i| i["item"] == "Nested cut" && i["skipped"] == true)
        );
        let project = Project::load(path).unwrap();
        assert_eq!(project.name, "Main Edit");
        assert_eq!(
            (
                project.canvas.width,
                project.canvas.height,
                project.canvas.fps
            ),
            (1920, 1080, 30)
        );
        let items = project
            .tracks
            .iter()
            .flat_map(|t| &t.items)
            .collect::<Vec<_>>();
        let video = items.iter().find(|it| it.name == "Picture shot").unwrap();
        let audio = items.iter().find(|it| it.name == "Audio shot").unwrap();
        assert_eq!((video.start.secs(), video.end.secs()), (1.0, 4.0));
        assert_eq!((audio.start.secs(), audio.end.secs()), (0.5, 4.5));
        let Content::Video {
            media,
            src_in,
            audio: None,
            look,
            ..
        } = &video.content
        else {
            panic!("expected picture and audio on separate tracks")
        };
        assert_eq!(src_in.secs(), 2.0);
        assert_eq!(look.crop.left, 12.5);
        assert_eq!(look.transition_in.as_ref().unwrap().preset, "dissolve");
        assert_eq!(
            project.media_path(path, media).unwrap(),
            f.path("media/linked.mov")
        );
        let Content::Audio { src_in, gain, .. } = &audio.content else {
            panic!("expected split audio")
        };
        assert_eq!(src_in.secs(), 1.5);
        assert_eq!(gain.fade_in.unwrap().secs(), 0.25);
        assert_eq!(gain.fade_out.unwrap().secs(), 0.5);
    };
    check(&cli, &f.path("cli.plastic"));
    check(&mcp, &f.path("tool.plastic"));
    assert_eq!(fs::read_to_string(f.path("linked.prproj")).unwrap(), xml);
}

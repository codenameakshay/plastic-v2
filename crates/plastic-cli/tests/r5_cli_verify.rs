#[path = "../../../parity/contracts/support.rs"]
mod support;

use serde_json::{Value, json};
use std::{fs, os::unix::fs::MetadataExt, path::Path};
use support::{Fixture, parse_json};

#[test]
fn verify_lints_saved_bundle_references_without_importing_or_writing() {
    let f = Fixture::new();
    let mut saved = json!({
        "format": plastic_core::format_ids::BUNDLE_FORMAT, "version": 1, "media": [],
        "project": {
            "id": "foreign", "name": "Foreign edit", "aspectRatio": "16:9",
            "tracks": [{"id": "video", "type": "video"}],
            "timelineItems": [
                {"id": "title", "type": "text", "trackId": "video", "mediaItemId": "used"},
                {"id": "detached", "type": "text", "trackId": "deleted-track"}
            ],
            "media": [
                {"id": "old-title", "data": {"type": "text"}},
                {"id": "old-code", "data": {"type": "code"}},
                {"id": "used", "data": {"type": "text"}}
            ]
        }
    });
    let bundle = f.path("foreign edit");
    let project_json = bundle.join("project.json");
    f.write(
        "foreign edit/media/original.bin",
        "original media bytes",
    );
    let verify = |save: &Value, expected_status| {
        f.write("foreign edit/project.json", &save.to_string());
        let before = [
            snapshot(&bundle),
            snapshot(&f.path("library")),
            snapshot(&f.path("home")),
        ];
        let result = f.output(&["verify", "./foreign edit", "--json"], None);
        assert_eq!(result.status.code(), Some(expected_status), "{result:?}");
        assert_eq!(
            [
                snapshot(&bundle),
                snapshot(&f.path("library")),
                snapshot(&f.path("home"))
            ],
            before
        );
        parse_json(&String::from_utf8(result.stdout).unwrap())
    };

    let report = verify(&saved, 1);
    assert_eq!(report["id"], "foreign");
    assert_eq!(report["ok"], false);
    assert_eq!(report["errors"], 1);
    assert_eq!(report["warnings"], 2);
    let issues = report["issues"].as_array().unwrap();
    assert_eq!(issues.len(), 3, "{report}");
    assert_eq!(issues[0]["ruleId"], "missing-track");
    assert_eq!(issues[0]["severity"], "error");
    assert_eq!(issues[0]["itemIds"], json!(["detached"]));
    assert!(
        issues[0]["description"]
            .as_str()
            .unwrap()
            .contains("deleted-track")
    );
    for (issue, unused) in issues[1..].iter().zip(["old-title", "old-code"]) {
        assert_eq!(issue["ruleId"], "orphaned-graphics");
        assert_eq!(issue["severity"], "warning");
        assert!(issue["description"].as_str().unwrap().contains(unused));
    }

    saved["project"]["timelineItems"]
        .as_array_mut()
        .unwrap()
        .pop();
    let report = verify(&saved, 0);
    assert_eq!(report["ok"], true);
    assert_eq!(report["warnings"], 2);
    let before = snapshot(&bundle);
    let denied = f.output(&["verify", "./foreign edit", "--fix-joins"], None);
    assert_eq!(denied.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&denied.stderr).contains("bundle verification is read-only")
    );
    assert_eq!(snapshot(&bundle), before);
    assert_eq!(fs::read_to_string(project_json).unwrap(), saved.to_string());

    let native = f.json(&["verify", "$project"]);
    f.json(&["project", "rename", "$project", "Plastic cut.bundle"]);
    assert_eq!(
        f.json(&["verify", "Plastic cut.bundle"])["id"],
        native["id"]
    );
}

#[test]
fn verify_falls_back_to_the_normal_loader_for_non_bundle_paths() {
    let f = Fixture::new();

    let plain_file = f.path("plain-file.json");
    fs::write(&plain_file, "{}").unwrap();
    assert_normal_loader_error(&f, &plain_file, "plain-file.json");

    let missing_absolute = f.path("missing/absolute.plastic");
    assert_normal_loader_error(&f, &missing_absolute, missing_absolute.to_str().unwrap());

    let missing_relative = f.path("missing/relative.plastic");
    assert_normal_loader_error(&f, &missing_relative, "missing/relative.plastic");

    let unreadable = f.path("unreadable/project.json");
    fs::create_dir_all(&unreadable).unwrap();
    assert_normal_loader_error(&f, unreadable.parent().unwrap(), "unreadable");

    let malformed = f.path("malformed/project.json");
    f.write("malformed/project.json", "{not json");
    assert_normal_loader_error(&f, malformed.parent().unwrap(), "malformed");

    // Existing coverage in the bundle-lint test verifies a native Plastic project normally.
}

fn assert_normal_loader_error(f: &Fixture, project: &Path, argument: &str) {
    let baseline = plastic_core::model::Project::load_revision(project)
        .unwrap_err()
        .to_string()
        .replace(&project.to_string_lossy().to_string(), argument);
    let result = f.output(&["verify", argument, "--json"], None);
    assert_ne!(result.status.code(), Some(0), "{result:?}");
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(stderr.contains(&baseline), "verify error differed from normal loader baseline;\nexpected: {baseline}\nactual: {stderr}");
}

fn snapshot(root: &Path) -> Vec<(std::path::PathBuf, u64, std::time::SystemTime, Vec<u8>)> {
    let metadata = fs::symlink_metadata(root).unwrap();
    let bytes = if metadata.is_dir() {
        Vec::new()
    } else {
        fs::read(root).unwrap()
    };
    let mut entries = vec![(
        root.to_owned(),
        metadata.ino(),
        metadata.modified().unwrap(),
        bytes,
    )];
    if metadata.is_dir() {
        let mut children: Vec<_> = fs::read_dir(root)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect();
        children.sort();
        entries.extend(children.iter().flat_map(|path| snapshot(path)));
    }
    entries
}

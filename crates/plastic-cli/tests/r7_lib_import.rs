#[path = "../../../parity/contracts/support.rs"]
mod support;

use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Output};
use support::Scratch;

fn plastic(scratch: &Scratch) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_plastic"));
    cmd.env("HOME", scratch.0.join("home"))
        .env("PLASTIC_LIBRARY", scratch.0.join("library"))
        .env("TMPDIR", &scratch.0);
    cmd
}

fn import(scratch: &Scratch, bundle: &Path, project: &Path) -> Output {
    plastic(scratch)
        .arg("import")
        .arg(bundle)
        .arg("--out")
        .arg(project)
        .output()
        .unwrap()
}

fn read_recipe(scratch: &Scratch, project: &Path, path: &str) -> Value {
    let request = json!({
        "jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": "read_recipe", "arguments": {"project": project, "path": path}},
    });
    let reply = support::passed(support::run(
        plastic(scratch).arg("mcp"),
        Some(&format!("{request}\n")),
    ));
    support::parse_json(&reply)["result"].clone()
}

fn empty_bundle(scratch: &Scratch) -> std::path::PathBuf {
    fs::create_dir(scratch.0.join("home")).unwrap();
    fs::create_dir(scratch.0.join("library")).unwrap();
    let bundle = scratch.0.join("empty.bundle");
    fs::create_dir(&bundle).unwrap();
    fs::write(
        bundle.join("project.json"),
        json!({
            "format": plastic_core::format_ids::BUNDLE_FORMAT, "version": 1, "media": [],
            "project": {"id": "empty", "name": "Empty", "aspectRatio": "16:9", "media": []}
        })
        .to_string(),
    )
    .unwrap();
    bundle
}

#[test]
fn r7_lib_import_preserves_the_recipe_tree() {
    let scratch = Scratch::new();
    let bundle = empty_bundle(&scratch);
    let project = scratch.0.join("library/imported.plastic");
    fs::create_dir_all(bundle.join("recipe/templates/empty")).unwrap();
    for (name, bytes) in [
        ("recipe/RECIPE.md", &b"Read the kit."[..]),
        ("recipe/templates/guide.png", &b"\0\xff\n"[..]),
    ] {
        fs::write(bundle.join(name), bytes).unwrap();
    }
    let guide = "recipe/templates/guide.png";
    fs::set_permissions(bundle.join(guide), fs::Permissions::from_mode(0o640)).unwrap();

    support::passed(import(&scratch, &bundle, &project));
    assert!(project.join("recipe/templates/empty").is_dir());
    for name in ["recipe/RECIPE.md", "recipe/templates/guide.png"] {
        assert_eq!(
            fs::read(project.join(name)).unwrap(),
            fs::read(bundle.join(name)).unwrap()
        );
    }
    assert_eq!(
        fs::metadata(project.join(guide))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o640
    );
    let recipe = read_recipe(&scratch, &project, "recipe/RECIPE.md");
    assert_eq!(recipe["isError"], false, "{recipe}");
    assert_eq!(recipe["content"][0]["text"], "Read the kit.");
    let traversal = read_recipe(&scratch, &project, "recipe/../project.json");
    assert_eq!(traversal["isError"], true, "{traversal}");
    assert!(
        traversal["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("traversal"),
        "{traversal}"
    );
    fs::write(project.join("recipe/RECIPE.md"), "local edit").unwrap();
    assert_eq!(
        fs::read(bundle.join("recipe/RECIPE.md")).unwrap(),
        b"Read the kit."
    );
}

#[test]
fn r7_lib_import_rejects_a_recipe_symlink_and_cleans_up() {
    let scratch = Scratch::new();
    let bundle = empty_bundle(&scratch);
    let project = scratch.0.join("library/imported.plastic");
    let link = bundle.join("recipe/templates/link.txt");
    fs::create_dir_all(link.parent().unwrap()).unwrap();
    let outside = scratch.0.join("outside.txt");
    fs::write(&outside, "outside the bundle").unwrap();
    std::os::unix::fs::symlink(&outside, &link).unwrap();

    let output = import(&scratch, &bundle, &project);
    assert!(!output.status.success(), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("not a regular recipe file or directory"),
        "{output:?}"
    );
    assert!(!project.exists(), "failed import left a destination bundle");
    assert_eq!(fs::read_link(link).unwrap(), outside);
}

#[test]
fn r7_lib_import_rejects_a_symlinked_recipe_directory() {
    let scratch = Scratch::new();
    let bundle = empty_bundle(&scratch);
    let project = scratch.0.join("library/imported.plastic");
    let outside = scratch.0.join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("RECIPE.md"), "outside the bundle").unwrap();
    std::os::unix::fs::symlink(&outside, bundle.join("recipe")).unwrap();

    let output = import(&scratch, &bundle, &project);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("not a regular recipe directory"),
        "{output:?}"
    );
    assert!(!project.exists());
    assert_eq!(fs::read_link(bundle.join("recipe")).unwrap(), outside);
}

#[test]
fn r7_lib_import_does_not_overwrite_an_existing_destination() {
    let scratch = Scratch::new();
    let bundle = empty_bundle(&scratch);
    let project = scratch.0.join("library/imported.plastic");
    for (root, text) in [(&bundle, "source recipe"), (&project, "existing recipe")] {
        fs::create_dir_all(root.join("recipe")).unwrap();
        fs::write(root.join("recipe/RECIPE.md"), text).unwrap();
    }
    fs::write(project.join("project.json"), b"existing project").unwrap();

    let output = import(&scratch, &bundle, &project);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert_eq!(
        fs::read(project.join("project.json")).unwrap(),
        b"existing project"
    );
    assert_eq!(
        fs::read(project.join("recipe/RECIPE.md")).unwrap(),
        b"existing recipe"
    );
}

#[test]
fn r7_lib_import_rejects_destinations_inside_the_source() {
    let scratch = Scratch::new();
    let bundle = empty_bundle(&scratch);
    fs::create_dir(bundle.join("recipe")).unwrap();
    fs::write(bundle.join("recipe/RECIPE.md"), "source recipe").unwrap();
    let alias = scratch.0.join("alias");
    std::os::unix::fs::symlink(&bundle, &alias).unwrap();

    for project in [
        bundle.join("created/imported.plastic"),
        bundle.join("recipe/../created/imported.plastic"),
        alias.join("created/imported.plastic"),
        scratch
            .0
            .join("missing/../empty.bundle/created/imported.plastic"),
    ] {
        let output = import(&scratch, &bundle, &project);
        assert_eq!(
            output.status.code(),
            Some(1),
            "{}: {output:?}",
            project.display()
        );
        assert!(
            !bundle.join("created").exists(),
            "import wrote into the source bundle"
        );
        assert!(
            !scratch.0.join("missing").exists(),
            "import created a parent before rejecting traversal"
        );
    }
}

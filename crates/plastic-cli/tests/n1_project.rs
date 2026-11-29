#[path = "../../../parity/contracts/support.rs"]
mod support;

use std::fs;
#[cfg(target_os = "macos")]
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::Command;
use support::{Fixture, passed, run};

#[cfg(target_os = "macos")]
struct TrashVolume(PathBuf);

#[cfg(target_os = "macos")]
impl Drop for TrashVolume {
    fn drop(&mut self) {
        passed(run(
            Command::new("/usr/bin/hdiutil").arg("detach").arg(&self.0),
            None,
        ));
    }
}

#[cfg(target_os = "macos")]
#[test]
fn project_remove_aliases_require_confirmation_and_recover_from_volume_trash() {
    use std::os::unix::fs::MetadataExt;

    let f = Fixture::new();
    let image = f.path("trash.sparseimage");
    let mount = f.path("trash-mount");
    fs::create_dir(&mount).unwrap();
    let hdiutil = || {
        let mut command = Command::new("/usr/bin/hdiutil");
        command
            .env("HOME", f.path("home"))
            .env("PLASTIC_LIBRARY", f.path("library"));
        command
    };
    passed(run(
        hdiutil()
            .args([
                "create",
                "-type",
                "SPARSE",
                "-size",
                "128m",
                "-fs",
                "APFS",
                "-volname",
                "Plastic N1 Fixture",
            ])
            .arg(&image),
        None,
    ));
    passed(run(
        hdiutil()
            .args(["attach", "-nobrowse", "-noautoopen", "-mountpoint"])
            .arg(&mount)
            .arg(&image),
        None,
    ));
    let volume = TrashVolume(mount);
    let device = fs::metadata(&volume.0).unwrap().dev();
    assert_ne!(
        device,
        fs::metadata(&f.dir.0).unwrap().dev(),
        "not an isolated volume"
    );
    let library = volume.0.join("library");
    fs::create_dir(&library).unwrap();
    let uid = passed(run(Command::new("/usr/bin/id").arg("-u"), None));
    let trash = volume.0.join(".Trashes").join(uid.trim());
    let original = fs::read(f.path("clip.mp4")).unwrap();

    let remove = |alias: &str, project: &Path, confirm: Option<&str>| {
        let mut cmd = f.command();
        cmd.env("PLASTIC_LIBRARY", &library)
            .args(["--json", "project", alias])
            .arg(project);
        if let Some(flag) = confirm {
            cmd.arg(flag);
        }
        run(&mut cmd, None)
    };
    let assert_refused = |output: std::process::Output, message: &str| {
        assert!(!output.status.success(), "{output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(message),
            "{output:?}"
        );
    };

    let outside_dir = volume.0.join("library-neighbor");
    fs::create_dir(&outside_dir).unwrap();
    let outside = outside_dir.join("outside.plastic");
    f.json(&["project", "save-as", "$project", outside.to_str().unwrap()]);
    let manifest = fs::read(outside.join("project.json")).unwrap();
    symlink(&outside_dir, library.join("linked-parent")).unwrap();
    symlink(&outside, library.join("linked.plastic")).unwrap();
    for (path, message) in [
        (outside.clone(), "outside the project library"),
        (
            library.join("linked-parent/outside.plastic"),
            "outside the project library",
        ),
        (
            library.join("linked.plastic"),
            "other than a .plastic project folder",
        ),
    ] {
        assert_refused(remove("rm", &path, Some("-y")), message);
        assert_eq!(fs::read(outside.join("project.json")).unwrap(), manifest);
        assert!(!trash.join("outside.plastic").try_exists().unwrap());
    }

    for (alias, confirmation, suffix) in [
        ("rm", "-y", "short"),
        ("rm", "--yes", "long"),
        ("remove", "-y", "short"),
        ("remove", "--yes", "long"),
    ] {
        let name = format!("n1-{alias}-{suffix}.plastic");
        let project = library.join(&name);
        f.json(&["project", "save-as", "$project", project.to_str().unwrap()]);
        let before_move = fs::metadata(&project).unwrap();
        assert_eq!(before_move.dev(), device);
        let listing = f.json(&["media", "ls", project.to_str().unwrap()]);
        let source = Path::new(listing["media"][0]["path"].as_str().unwrap());
        let relative = source.strip_prefix(&project).unwrap().to_owned();
        assert_eq!(fs::read(source).unwrap(), original);
        let manifest = fs::read(project.join("project.json")).unwrap();
        assert_refused(remove(alias, &project, None), "--yes");
        let state = project.join(".plastic/app.json");
        fs::create_dir_all(state.parent().unwrap()).unwrap();
        fs::write(
            &state,
            serde_json::json!({"pid": std::process::id()}).to_string(),
        )
        .unwrap();
        assert_refused(
            remove(alias, &project, Some(confirmation)),
            "close the project in the editor",
        );
        assert_eq!(fs::read(project.join("project.json")).unwrap(), manifest);
        assert!(!trash.join(&name).try_exists().unwrap());
        fs::remove_file(state).unwrap();
        let reply = support::parse_json(&passed(remove(alias, &project, Some(confirmation))));
        assert_eq!(reply["trashed"], project.to_str().unwrap());
        assert!(!project.try_exists().unwrap());

        let trashed = trash.join(&name);
        let after_move = fs::metadata(&trashed).unwrap();
        assert_eq!(
            (after_move.dev(), after_move.ino()),
            (device, before_move.ino())
        );
        assert_eq!(fs::read(trashed.join("project.json")).unwrap(), manifest);
        assert_eq!(fs::read(trashed.join(relative)).unwrap(), original);
        fs::rename(&trashed, &project).unwrap();
        assert_eq!(
            f.json(&["media", "ls", project.to_str().unwrap()])["media"][0]["exists"],
            true
        );
        assert_eq!(fs::read(f.path("clip.mp4")).unwrap(), original);
        assert!(f.project.join("project.json").is_file());
    }
}

#[test]
fn save_as_is_one_portable_file_with_embedded_media_and_missing_report() {
    let f = Fixture::new();
    let bytes = fs::read(f.path("clip.mp4")).unwrap();
    f.json(&["media", "add", "$project", "still.png", "--id", "absent"]);
    let listing = f.json(&["media", "ls", "$project"]);
    let absent = listing["media"][0]["path"].as_str().unwrap();
    assert_eq!(listing["media"][0]["id"], "absent");
    fs::remove_file(absent).unwrap();
    let reply = f.json(&["project", "save-as", "$project", "share.plasticproj"]);
    assert_eq!(reply["missing"], serde_json::json!(["absent"]));
    let archive = f.path("share.plasticproj");
    assert!(archive.is_file());
    let copy = f.path("portable.plastic");
    fs::create_dir(&copy).unwrap();
    passed(run(
        Command::new("/usr/bin/unzip")
            .arg("-q")
            .arg(&archive)
            .arg("-d")
            .arg(&copy),
        None,
    ));
    fs::remove_file(f.path("clip.mp4")).unwrap();
    let rows = f.json(&["media", "ls", copy.to_str().unwrap()]);
    assert_eq!(rows["media"][0]["id"], "absent");
    assert_eq!(rows["media"][0]["exists"], false);
    assert_eq!(rows["media"][1]["id"], "source");
    assert_eq!(rows["media"][1]["items"], 1);
    let source = Path::new(rows["media"][1]["path"].as_str().unwrap());
    assert!(source.starts_with(copy));
    assert_eq!(fs::read(source).unwrap(), bytes);
}

//! The project library and the name resolver, through the real binary with PLASTIC_LIBRARY pointing at a temp folder.

use std::path::{Path, PathBuf};
use std::process::Command;

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("plastic-library-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn plastic(cwd: &Path, library: &Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_plastic")).args(args).current_dir(cwd).env("PLASTIC_LIBRARY", library).output().unwrap()
}

fn project(root: &Path, folder: &str, name: &str) -> PathBuf {
    let dir = root.join(folder);
    std::fs::create_dir_all(&dir).unwrap();
    let json = format!(r#"{{"format":"plastic-project","version":1,"project":{{"id":"x","name":"{name}","canvas":{{"width":16,"height":16,"fps":30,"sample_rate":48000}},"media":{{}},"tracks":[{{"id":"t","name":"T","kind":"video","visible":true,"muted":false,"items":[]}}]}}}}"#);
    std::fs::write(dir.join("project.json"), json).unwrap();
    dir
}

#[test]
fn projects_lists_the_library_and_names_resolve_through_it() {
    let (lib, cwd) = (scratch("lib"), scratch("cwd"));
    project(&lib, "Alpha.plastic", "Alpha");
    project(&lib, "Beta.plastic", "Beta");
    project(&cwd, "Beta.plastic", "Beta again");
    project(&cwd, "Local.plastic", "Local");
    std::fs::create_dir_all(lib.join("notes.plastic")).unwrap();

    let list = plastic(&cwd, &lib, &["projects"]);
    assert!(list.status.success(), "{}", String::from_utf8_lossy(&list.stderr));
    let out: serde_json::Value = serde_json::from_slice(&list.stdout).unwrap();
    let mut names: Vec<_> = out["projects"].as_array().unwrap().iter().map(|p| p["name"].as_str().unwrap().to_string()).collect();
    names.sort();
    assert_eq!(names, ["Alpha", "Beta", "Beta again", "Local"]);
    let alpha = out["projects"].as_array().unwrap().iter().find(|p| p["name"] == "Alpha").unwrap();
    assert_eq!((alpha["tracks"].as_u64(), alpha["items"].as_u64(), alpha["duration"].as_f64()), (Some(1), Some(0), Some(0.0)));
    assert!(alpha["path"].as_str().unwrap().ends_with("Alpha.plastic") && alpha["modified"].as_u64().unwrap() > 0);

    let shown = plastic(&cwd, &lib, &["show", "alpha"]);
    assert!(shown.status.success(), "{}", String::from_utf8_lossy(&shown.stderr));
    assert_eq!(serde_json::from_slice::<serde_json::Value>(&shown.stdout).unwrap()["name"], "Alpha");
    assert!(plastic(&cwd, &lib, &["show", "Local"]).status.success(), "the current directory is searched");

    let ambiguous = plastic(&cwd, &lib, &["show", "Beta"]);
    let err = String::from_utf8_lossy(&ambiguous.stderr);
    assert!(!ambiguous.status.success() && err.contains("ambiguous") && err.matches("Beta.plastic").count() == 2, "{err}");
    let missing = plastic(&cwd, &lib, &["show", "Nope"]);
    assert!(!missing.status.success() && String::from_utf8_lossy(&missing.stderr).contains("no project Nope"));

    let other = scratch("other");
    let rooted = plastic(&other, &lib, &["projects", "--root", other.to_str().unwrap()]);
    assert_eq!(serde_json::from_slice::<serde_json::Value>(&rooted.stdout).unwrap()["projects"].as_array().unwrap().len(), 0);
    for d in [lib, cwd, other] {
        std::fs::remove_dir_all(d).unwrap();
    }
}

#[path = "support/n4_cli_scratch.rs"]
mod scratch;

use scratch::{Scratch, json_output};
use serde_json::json;
use std::{
    fs,
    io::Write,
    os::unix::fs::PermissionsExt,
    process::Stdio,
    time::{Duration, Instant},
};

#[test]
fn root_overrides_the_environment_for_creation_listing_and_resolution() {
    let s = Scratch::new();
    let run = |args: &[&str]| json_output(s.cli().args(args).output().unwrap());
    let root = s.path("other library");
    let root = root.to_str().unwrap();
    let project = s.path("other library/Test cut.plastic");

    let created = run(&["--root", root, "project", "create", "Test cut"]);
    assert_eq!(created["project"], json!(project));
    assert!(project.join("project.json").is_file());
    assert_eq!(run(&["project", "list"])["projects"], json!([]));

    for args in [
        vec!["--root", root, "project", "list"],
        vec!["project", "list", "--root", root],
        vec!["projects", "--root", root],
    ] {
        let listed = run(&args);
        assert_eq!(listed["root"], root);
        assert_eq!(listed["projects"].as_array().unwrap().len(), 1);
        assert_eq!(listed["projects"][0]["path"], json!(project));
    }
    assert_eq!(
        run(&["project", "show", "test cut", &format!("--root={root}")])["path"],
        json!(project.canonicalize().unwrap())
    );
    assert!(
        !s.cli()
            .args(["show", "Test cut"])
            .output()
            .unwrap()
            .status
            .success()
    );

    let literal = run(&["project", "create", "--", "--root=literal"]);
    assert_eq!(
        literal["project"],
        json!(s.path("library/--root=literal.plastic"))
    );
}

#[test]
fn root_expands_home_and_keeps_missing_relative_roots_absolute() {
    let s = Scratch::new();
    let run = |args: &[&str]| json_output(s.cli().args(args).output().unwrap());
    let cwd = s.path("caller");
    fs::create_dir(&cwd).unwrap();
    let missing = cwd.join("relative library");
    let listed = json_output(
        s.cli()
            .current_dir(&cwd)
            .args(["projects", "--root", "relative library"])
            .output()
            .unwrap(),
    );
    assert_eq!(listed["root"], json!(missing));
    assert_eq!(listed["projects"], json!([]));
    assert!(!missing.exists());

    let home_root = s.path("home/home library");
    let project = home_root.join("Home cut.plastic");
    assert_eq!(
        run(&["project", "create", "Home cut", "--root", "~/home library"])["project"],
        json!(project)
    );
    assert_eq!(
        run(&["project", "ls", "--root=~/home library"])["root"],
        json!(home_root)
    );
    assert_eq!(
        run(&["show", "Home cut", "--root=~/home library"])["name"],
        "Home cut"
    );
    assert!(!s.path("~").exists());
    assert_eq!(
        run(&["--root", "~", "project", "list"])["root"],
        json!(s.path("home"))
    );
}

#[test]
fn root_reaches_the_mcp_worker_and_editor_child() {
    let s = Scratch::new();
    let root = s.path("selected library");
    let made = json_output(
        s.cli()
            .args([
                "--root",
                "selected library",
                "project",
                "create",
                "Selected cut",
            ])
            .output()
            .unwrap(),
    );
    let decoy = json_output(
        s.cli()
            .args(["project", "create", "Selected cut"])
            .output()
            .unwrap(),
    );
    let mut child = s
        .cli()
        .args(["mcp", "--root=selected library"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    writeln!(
        child.stdin.take().unwrap(),
        "{}",
        json!({
            "jsonrpc":"2.0", "id":1,"method":"tools/call",
            "params": {"name":"print_timeline", "arguments":{"project":"Selected cut"}}
        })
    )
    .unwrap();
    let reply = json_output(child.wait_with_output().unwrap());
    let contents = reply["result"]["content"][0]["text"].as_str().unwrap();
    let selected = fs::read_to_string(root.join("Selected cut.plastic/timeline.tsx")).unwrap();
    let other = fs::read_to_string(s.path("library/Selected cut.plastic/timeline.tsx")).unwrap();
    assert_ne!(selected, other);
    let revision_line = |source: &str| {
        source
            .lines()
            .find(|line| line.starts_with("// plastic:rev "))
            .unwrap()
            .to_owned()
    };
    assert!(contents.contains(&revision_line(&selected)), "{reply}");
    assert!(!contents.contains(&revision_line(&other)), "{reply}");
    assert_ne!(made["project"], decoy["project"]);

    let cli = s.path("bin/plastic");
    fs::create_dir(cli.parent().unwrap()).unwrap();
    fs::copy(env!("CARGO_BIN_EXE_plastic"), &cli).unwrap();
    let editor = s.path("bin/plastic-preview");
    fs::write(&editor, "#!/bin/bash\nset -euo pipefail\n# --no-activate\ncd \"$1\"\nprintf '%s\\n' \"$PWD\" \"$PLASTIC_LIBRARY\" > \"$HOME/editor-started\"\n# `project open` waits until the editor publishes its window state.\nmkdir -p .plastic\nprintf '{\"pid\":%d}' $$ > .plastic/app.json\nsleep 2\n").unwrap();
    fs::set_permissions(&editor, fs::Permissions::from_mode(0o755)).unwrap();
    let mut open = s.command(cli);
    json_output(
        open.args([
            "project",
            "open",
            "Selected cut",
            "--root",
            "selected library",
        ])
        .output()
        .unwrap(),
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    let receipt = loop {
        if let Ok(contents) = fs::read_to_string(s.path("home/editor-started"))
            && contents.lines().count() == 2
            && contents.ends_with('\n')
        {
            break contents;
        }
        assert!(
            Instant::now() < deadline,
            "the editor stub did not receive a project"
        );
        std::thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(
        receipt,
        format!(
            "{}\n{}\n",
            root.join("Selected cut.plastic")
                .canonicalize()
                .unwrap()
                .display(),
            root.display()
        )
    );
}

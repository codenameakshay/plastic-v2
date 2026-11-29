use super::*;
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    time::{Duration, Instant},
};

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).expect("clean recovery launch fixture");
    }
}

#[test]
fn f2_recovery_replays_the_original_draft_and_home_does_not() -> Result<()> {
    let temp = std::env::temp_dir();
    let made = Command::new("/usr/bin/mktemp")
        .current_dir(&temp)
        .args(["-d", "f2_recovery_launch.XXXXXXXX"])
        .output()?;
    assert!(made.status.success());
    let scratch = Scratch(temp.join(String::from_utf8(made.stdout)?.trim()));
    let dir = &scratch.0;
    fs::create_dir(dir.join("home"))?;
    fs::create_dir(dir.join("library"))?;
    let script = r#"#!/bin/zsh
set -euo pipefail
export HOME="${0:h}/home" PLASTIC_LIBRARY="${0:h}/library"
printf '%s' "" > "$0.args"
for arg in "$@"; do printf '%s\n' "$arg" >> "$0.args"; done
/bin/cat > "$0.stdin.tmp"
/bin/mv "$0.stdin.tmp" "$0.stdin"
"#;
    let exe = dir.join("plastic-preview");
    let cli = dir.join("plastic");
    for recorder in [&exe, &cli] {
        fs::write(recorder, script)?;
        fs::set_permissions(recorder, fs::Permissions::from_mode(0o700))?;
    }
    let wait_record = |name: &str| -> Result<String> {
        let path = dir.join(name);
        let deadline = Instant::now() + Duration::from_secs(3);
        while !path.is_file() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        let content = fs::read_to_string(&path)?;
        fs::remove_file(path)?;
        Ok(content)
    };
    let flag = crate::chat::dashboard::DRAFT_STDIN;
    let args = vec![
        "clip collection.plastic".to_owned(),
        "--at".into(),
        "1.25".into(),
        flag.into(),
    ];
    let draft = "Keep the speaker’s pause.\nUse this exact second line.\n";
    let launch = RecoveryLaunch::Editor {
        args: args.clone(),
        draft: Some(draft.into()),
    };
    launch.run(&exe, true)?;
    assert_eq!(wait_record("plastic-preview.stdin")?, draft);
    assert_eq!(
        fs::read_to_string(dir.join("plastic-preview.args"))?,
        args.join("\n") + "\n"
    );

    launch.run(&exe, false)?;
    assert_eq!(wait_record("plastic-preview.stdin")?, "");
    assert_eq!(fs::read_to_string(dir.join("plastic-preview.args"))?, "");

    let launch = RecoveryLaunch::Library {
        project: PathBuf::from("clip collection.plastic"),
        at: Some(1.25),
    };
    launch.run(&exe, true)?;
    assert_eq!(wait_record("plastic.stdin")?, "");
    assert_eq!(
        fs::read_to_string(dir.join("plastic.args"))?,
        "project\nopen\n--focus\n--at\n1.25\nclip collection.plastic\n"
    );

    let launch = RecoveryLaunch::Library {
        project: PathBuf::from("clip collection.plastic"),
        at: None,
    };
    launch.run(&exe, true)?;
    assert_eq!(wait_record("plastic.stdin")?, "");
    assert_eq!(
        fs::read_to_string(dir.join("plastic.args"))?,
        "project\nopen\n--focus\nclip collection.plastic\n"
    );
    Ok(())
}

#[test]
fn f2_retry_keeps_the_failure_window_when_the_editor_quits_at_launch() -> Result<()> {
    let temp = std::env::temp_dir();
    let made = Command::new("/usr/bin/mktemp")
        .current_dir(&temp)
        .args(["-d", "f2_recovery_quit.XXXXXXXX"])
        .output()?;
    assert!(made.status.success());
    let scratch = Scratch(temp.join(String::from_utf8(made.stdout)?.trim()));
    let exe = scratch.0.join("plastic-preview");
    fs::write(&exe, "#!/bin/sh\n/bin/cat >/dev/null\nexit 3\n")?;
    fs::set_permissions(&exe, fs::Permissions::from_mode(0o700))?;
    let launch = RecoveryLaunch::Editor {
        args: vec!["broken.plastic".into()],
        draft: Some("keep me".into()),
    };
    let error = launch.run(&exe, true).expect_err("a crashed editor is not a reopen");
    assert!(format!("{error:#}").contains("quit while opening"), "{error:#}");
    let error = launch.run(&exe, false).expect_err("a crashed picker is not a reopen");
    assert!(format!("{error:#}").contains("quit while opening"), "{error:#}");
    Ok(())
}

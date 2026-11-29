#[path = "../../../parity/contracts/support.rs"]
mod support;
#[path = "support/c1_cli_preview.rs"]
mod preview;

use plastic_core::color::{LutSource, apply_lut, parse_cube};
use plastic_core::history::save_with_history_and_sidecar_if_revision;
use plastic_core::model::{Content, Project, Provenance};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use support::{Fixture, passed, run};

fn headless_open(f: &Fixture, input: &Path) -> std::process::Output {
    if !f.path("bin/plastic").exists() {
        preview::stub_preview(f);
    }
    let output = run(
        preview::stub_cli(f)
            .args(["--json", "project", "open"])
            .arg(input),
        None,
    );
    if output.status.success() {
        let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        let project = Path::new(report["project"].as_str().unwrap());
        assert_eq!(
            fs::read_to_string(project.join("launch-args")).unwrap(),
            format!("{}\n--no-activate\n", project.display()),
        );
        fs::write(project.join("stub-stop"), "").unwrap();
    }
    output
}

fn files(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn visit(root: &Path, dir: &Path, files: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for entry in fs::read_dir(dir).unwrap().map(Result::unwrap) {
            let path = entry.path();
            if entry.file_type().unwrap().is_dir() {
                visit(root, &path, files);
            } else {
                files.insert(
                    path.strip_prefix(root).unwrap().into(),
                    fs::read(&path).unwrap(),
                );
            }
        }
    }
    let mut files = BTreeMap::new();
    visit(dir, dir, &mut files);
    files
}

#[test]
fn r6_save_as_reopens_with_history_and_undo() {
    let f = Fixture::new();
    f.transcript();
    let mut project = Project::load(&f.project).unwrap();
    let old_file = f.path("historical.mp4");
    fs::copy(f.path("clip.mp4"), &old_file).unwrap();
    let mut old_media = project.media["source"].clone();
    old_media.path = old_file.clone();
    project.media.insert("historical".into(), old_media);
    project.save(&f.project).unwrap();
    let (earlier, rev) = Project::load_revision(&f.project).unwrap();
    let earlier_transcript = fs::read(f.project.join("transcript.json")).unwrap();
    let mut edit = earlier.clone();
    edit.media.remove("historical").unwrap();
    let Content::Text { text, .. } = &mut edit.tracks[0].items[0].content else {
        panic!("missing fixture title");
    };
    *text = "After the edit".into();
    let transcript =
        br#"[{"text":"Corrected","start":0.5,"end":0.75,"media":"source","src":[0.5,0.75]}]"#;
    save_with_history_and_sidecar_if_revision(
        &edit,
        &f.project,
        "Edit title and transcript",
        &rev,
        "transcript.json",
        transcript,
        Some(&earlier_transcript),
    )
    .unwrap();
    let edited = Project::load(&f.project).unwrap();
    assert_ne!(edited.tracks, earlier.tracks);
    let history = f.json(&["history", "$project"]);
    assert!(!history["revisions"].as_array().unwrap().is_empty());
    for dir in ["proxies", "cache", ".plastic", ".revs"] {
        f.write(
            &format!("library/demo.plastic/{dir}/regenerate.bin"),
            "do not archive",
        );
    }
    f.write("library/demo.plastic/keep.txt", "project asset");
    let original = files(&f.project);

    let archive = f.path("portable.plasticproj");
    f.json(&["project", "save-as", "$project", archive.to_str().unwrap()]);
    // ZIP timestamps have two-second resolution. Compare writes across a tick.
    std::thread::sleep(std::time::Duration::from_secs(2));
    f.json(&["project", "save-as", "$project", "repeat.plasticproj"]);
    let archived = fs::read(&archive).unwrap();
    let entries = passed(run(
        std::process::Command::new("/usr/bin/tar")
            .arg("-tf")
            .arg(&archive),
        None,
    ));
    assert!(
        entries
            .lines()
            .any(|entry| entry.starts_with(".revs/") && entry.ends_with(".meta.json"))
    );
    assert!(
        entries
            .lines()
            .all(|entry| { !entry.ends_with("regenerate.bin") && entry != ".project.lock" }),
        "{entries}"
    );

    let footage = fs::read(f.path("clip.mp4")).unwrap();
    fs::rename(f.path("clip.mp4"), f.path("unavailable.mp4")).unwrap();
    fs::remove_file(old_file).unwrap();

    let output = headless_open(&f, &archive);
    assert!(!String::from_utf8_lossy(&output.stderr).contains("missing media"));
    let report = support::parse_json(&passed(output));
    assert_eq!(report["missing_media"], serde_json::json!([]));
    let copy = Path::new(report["project"].as_str().unwrap());
    assert_ne!(copy, f.project);
    let reopened = Project::load(copy).unwrap();
    assert_eq!(reopened.tracks, edited.tracks);
    let media = reopened.media_path(copy, "source").unwrap();
    assert!(media.starts_with(copy));
    assert_eq!(fs::read(media).unwrap(), footage);
    assert_eq!(fs::read(copy.join("keep.txt")).unwrap(), b"project asset");
    assert_eq!(f.json(&["history", copy.to_str().unwrap()]), history);
    assert_eq!(fs::read(copy.join("transcript.json")).unwrap(), transcript);

    f.json(&["undo", copy.to_str().unwrap()]);
    let restored = Project::load(copy).unwrap();
    assert_eq!(restored.tracks, earlier.tracks);
    let historical = restored.media_path(copy, "historical").unwrap();
    assert!(historical.starts_with(copy));
    assert_eq!(fs::read(historical).unwrap(), footage);
    assert_eq!(
        fs::read(copy.join("transcript.json")).unwrap(),
        earlier_transcript
    );
    let duplicate = f.output(
        &["project", "save-as", "$project", archive.to_str().unwrap()],
        None,
    );
    assert!(!duplicate.status.success());
    assert!(String::from_utf8_lossy(&duplicate.stderr).contains("output already exists"));
    assert_eq!(files(&f.project), original);
    assert_eq!(fs::read(&archive).unwrap(), archived);
    assert!(
        fs::read(f.path("repeat.plasticproj")).unwrap() == archived,
        "unchanged project produced different archive bytes"
    );
}

#[test]
fn r6_archive_omits_private_state_and_host_paths_from_all_revisions() {
    let f = Fixture::new();
    let mut imported = Project::load(&f.project).unwrap();
    let host = f.path("private-original.bundle");
    imported.provenance = Some(Provenance {
        source: host.clone(),
        hashes: BTreeMap::from([(host.join("project.json"), "private-import-hash".into())]),
    });
    let mut lut =
        parse_cube("LUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n")
            .unwrap();
    let LutSource::Cube { file, .. } = &mut lut.source else {
        panic!("expected an embedded cube");
    };
    *file = Some(host.join("private-lut.cube"));
    for item in imported
        .tracks
        .iter_mut()
        .flat_map(|track| &mut track.items)
    {
        if let Content::Video { look, .. } = &mut item.content {
            look.color.lut = Some(lut.clone());
            look.source_mattes = Some(Box::new(plastic_core::model::SourceMattes {
                subject_occlusion: Some(serde_json::json!({
                    "enabled": true, "status": "ready",
                    "matteVideoPath": host.join("private-mask.mkv"),
                })),
                ..Default::default()
            }));
        }
    }
    imported.save(&f.project).unwrap();
    let original_title = imported.tracks[0].items[0].content.clone();
    let mut edited = imported;
    let Content::Text { text, .. } = &mut edited.tracks[0].items[0].content else {
        panic!("missing fixture title");
    };
    *text = "Edited import".into();
    plastic_core::history::save_with_history_if_revision_as(
        &edited,
        &f.project,
        "Edit imported title",
        None,
        Some("chat:private-turn"),
    )
    .unwrap();
    f.write("library/demo.plastic/.plastic/chat.json", "private-chat");
    f.write("library/demo.plastic/.env", "private-local-config");
    f.write(
        "library/demo.plastic/media/.DS_Store",
        "private-finder-state",
    );
    f.write(
        "library/demo.plastic/.revs/999.transcript",
        "private-orphan-transcript",
    );
    #[cfg(target_os = "macos")]
    {
        f.write("library/demo.plastic/asset.txt", "project asset");
        passed(run(
            std::process::Command::new("/usr/bin/xattr")
                .args([
                    "-w",
                    "com.example.portable-test",
                    "private-extended-attribute",
                ])
                .arg(f.project.join("asset.txt")),
            None,
        ));
    }
    let before = files(&f.project);

    f.json(&["project", "save-as", "$project", "private.plasticproj"]);
    let extracted = f.path("extracted");
    fs::create_dir(&extracted).unwrap();
    passed(run(
        std::process::Command::new("/usr/bin/tar")
            .arg("-xf")
            .arg(f.path("private.plasticproj"))
            .arg("-C")
            .arg(&extracted),
        None,
    ));
    let archived = files(&extracted);
    let archive = fs::read(f.path("private.plasticproj")).unwrap();
    assert!(
        !archive
            .windows(b"private-extended-attribute".len())
            .any(|bytes| bytes == b"private-extended-attribute")
    );
    for (path, bytes) in &archived {
        for private in [
            f.dir.0.to_str().unwrap(),
            "private-import-hash",
            "private-turn",
            "private-mask.mkv",
            "private-lut.cube",
            "private-chat",
            "private-local-config",
            "private-finder-state",
            "private-orphan-transcript",
        ] {
            assert!(
                !bytes
                    .windows(private.len())
                    .any(|b| b == private.as_bytes()),
                "{private} leaked through {}",
                path.display()
            );
        }
    }
    let copy = f.path("library/private.plastic");
    passed(headless_open(&f, &f.path("private.plasticproj")));
    let reopened = Project::load(&copy).unwrap();
    let sample = [0.3, 0.4, 0.9];
    let copied_lut = reopened
        .tracks
        .iter()
        .flat_map(|track| &track.items)
        .find_map(|item| match &item.content {
            Content::Video { look, .. } => look.color.lut.as_ref(),
            _ => None,
        })
        .unwrap();
    assert_eq!(apply_lut(copied_lut, sample), apply_lut(&lut, sample));
    assert_eq!(
        Project::load(&copy).unwrap().tracks[0].items[0].content,
        edited.tracks[0].items[0].content
    );
    f.json(&["undo", copy.to_str().unwrap()]);
    assert_eq!(
        Project::load(&copy).unwrap().tracks[0].items[0].content,
        original_title
    );
    assert_eq!(files(&f.project), before);
}

#[test]
fn r6_open_warns_about_each_missing_source_and_keeps_items() {
    let f = Fixture::new();
    let outside = f.path("outside.plastic");
    let mut p = Project::load(&f.project).unwrap();
    let first = p.media.get_mut("source").unwrap();
    first.name = "Interview camera".into();
    first.path = "missing-camera.mp4".into();
    let mut second = first.clone();
    second.name = "Interview wide shot".into();
    second.path = "missing-wide.mp4".into();
    p.media.insert("wide".into(), second);
    let track = p
        .tracks
        .iter_mut()
        .find(|t| {
            t.items
                .iter()
                .any(|i| matches!(i.content, Content::Video { .. }))
        })
        .unwrap();
    let mut item = track.items[0].clone();
    item.id = "wide-clip".into();
    let Content::Video { media, .. } = &mut item.content else {
        panic!("missing fixture clip");
    };
    *media = "wide".into();
    track.items.push(item);
    p.save_new(&outside).unwrap();

    let archive = f.path("offline.plasticproj");
    f.json(&[
        "project",
        "save-as",
        outside.to_str().unwrap(),
        archive.to_str().unwrap(),
    ]);
    let original = files(&outside);
    let archived = fs::read(&archive).unwrap();
    for input in [&outside, &archive, &f.project] {
        if input == &f.project {
            p.save(input).unwrap();
        }
        let output = headless_open(&f, input);
        let warnings = String::from_utf8_lossy(&output.stderr).into_owned();
        let report = support::parse_json(&passed(output));
        let copy = Path::new(report["project"].as_str().unwrap());
        let missing = report["missing_media"]
            .as_array()
            .expect("missing_media array");
        assert_eq!(missing.len(), 2);
        for (id, name, original) in [
            ("source", "Interview camera", "missing-camera.mp4"),
            ("wide", "Interview wide shot", "missing-wide.mp4"),
        ] {
            let entry = missing.iter().find(|media| media["id"] == id).unwrap();
            assert_eq!(entry["name"], name);
            let expected = if input == &archive {
                format!("media/{id}.mp4")
            } else {
                original.into()
            };
            assert_eq!(entry["path"], expected);
            assert!(
                warnings
                    .lines()
                    .any(|line| line.starts_with("warning: missing media ")
                        && line.contains(name)
                        && line.contains(id)
                        && line.contains(&expected)),
                "{warnings}"
            );
        }
        let opened = Project::load(copy).unwrap();
        assert_eq!(opened.tracks, p.tracks);
        for id in ["source", "wide"] {
            assert!(!opened.media_path(copy, id).unwrap().exists());
        }
    }
    assert_eq!(files(&outside), original);
    assert_eq!(fs::read(&archive).unwrap(), archived);
}

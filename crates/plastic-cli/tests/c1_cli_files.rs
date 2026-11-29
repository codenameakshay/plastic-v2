mod n1_support;
#[path = "support/c1_cli_preview.rs"]
mod preview;
#[path = "../../../parity/contracts/support.rs"]
mod support;

use plastic_core::history::save_with_history_and_sidecar_if_revision;
use plastic_core::model::{Content, Project};
use serde_json::json;
use std::{
    fs,
    io::Write,
    net::{TcpListener, TcpStream},
    path::Path,
    process::Command,
    sync::mpsc,
    thread,
    time::Duration,
};
use support::{Fixture, Scratch, parse_json, passed, run};

fn open(f: &Fixture, source: &Path) -> std::process::Output {
    run(
        preview::stub_cli(f)
            .args(["--json", "project", "open"])
            .arg(source),
        None,
    )
}

#[test]
fn save_as_without_extension_writes_the_same_portable_file() {
    let f = Fixture::new();
    let implicit = f.json(&["project", "save-as", "$project", "portable edit"]);
    assert_eq!(implicit["out"], "portable edit.plasticproj");
    assert!(!f.path("portable edit").exists());
    let archive = f.path("portable edit.plasticproj");
    let bytes = fs::read(&archive).unwrap();
    assert!(bytes.starts_with(b"PK\x03\x04"));
    f.json(&["project", "save-as", "$project", "explicit.plasticproj"]);
    assert_eq!(bytes, fs::read(f.path("explicit.plasticproj")).unwrap());

    let duplicate = f.output(&["project", "save-as", "$project", "portable edit"], None);
    assert!(!duplicate.status.success());
    assert_eq!(fs::read(archive).unwrap(), bytes);
    assert!(!f.path("portable edit").exists());

    f.json(&["project", "save-as", "$project", "folder.plastic"]);
    assert!(f.path("folder.plastic/project.json").is_file());
    f.json(&["package", "$project", "--out", "package-folder"]);
    assert!(f.path("package-folder/project.json").is_file());
}

#[test]
fn mcp_add_media_links_external_files_unless_copy_is_requested() {
    // User decision (parity/DECISIONS.md, "External imports stay linked"): a local file outside
    // temp and download folders stays where it is unless the caller asks for a copy.
    let f = Fixture::new();
    // A system temp input is always copied. Use a source outside the library and temp trees
    // so the test exercises the default rather than that guard.
    let parent = support::repo().join(".local");
    fs::create_dir_all(&parent).unwrap();
    let files = parent
        .canonicalize()
        .unwrap()
        .join(f.dir.0.file_name().unwrap())
        .with_extension("external");
    fs::create_dir(&files).unwrap();
    let external = Scratch(files);
    let linked = external.0.join("linked.png");
    let copied = external.0.join("copied.png");
    let bytes = fs::read(f.path("still.png")).unwrap();
    fs::write(&linked, &bytes).unwrap();
    fs::write(&copied, &bytes).unwrap();

    // Default: referenced in place, nothing written into the bundle.
    let result = n1_support::mcp_json(&f, "add_media", json!({"project":f.project,"file":linked}));
    assert_eq!(result["added"][0]["storage"], "reference", "{result}");
    assert!(!f.project.join("media/linked.png").exists());

    // Explicit copy: owned by the bundle and independent of the original.
    let result = n1_support::mcp_json(
        &f,
        "add_media",
        json!({"project":f.project,"file":copied,"copy":true}),
    );
    assert_eq!(result["added"][0]["storage"], "bundle", "{result}");
    let owned = f.project.join("media/copied.png");
    assert_eq!(fs::read(&owned).unwrap(), bytes);
    fs::write(&copied, b"changed original").unwrap();
    assert_eq!(fs::read(&owned).unwrap(), bytes);

    let listing = f.json(&["media", "ls", "$project"]);
    let find = |id: &str| {
        listing["media"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == id)
            .unwrap()
    };
    assert_eq!(Path::new(find("linked")["path"].as_str().unwrap()), linked);
    assert_eq!(Path::new(find("copied")["path"].as_str().unwrap()), owned);
    assert_eq!(fs::read(&linked).unwrap(), bytes);
}

#[test]
fn mcp_stale_timeline_cannot_publish_an_absolute_lut() {
    let f = Fixture::new();
    let lut = f.path("stale-look.cube");
    let cube = format!("LUT_3D_SIZE 2\n{}", "0 0 0\n".repeat(8));
    fs::write(&lut, &cube).unwrap();
    let printed = f.tsx();
    let revision = printed.lines()
        .find_map(|line| line.trim().strip_prefix("// plastic:rev "))
        .expect("source revision");
    let source = format!(
        "// plastic:rev {revision}\n\
         <timeline aspect=\"16:9\"><track id=\"picture\">\
         <clip id=\"target\" src=\"source\" start={{0}} end={{1}} \
         colorGrade={{{{lut:{{file:{:?}}}}}}} />\
         </track></timeline>",
        lut
    );
    let control = f.project.join(".plastic");
    let editor_lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(control.join("editor.lock"))
        .unwrap();
    editor_lock.lock().unwrap();

    let response = n1_support::mcp_call(
        &f,
        "apply_timeline",
        json!({"project": f.project, "source": source}),
    );

    assert_eq!(response["isError"], true, "{response}");
    let error = response["content"][0]["text"].as_str().unwrap();
    assert!(error.contains("older, different, or unverified") && error.contains("close the editor"), "{error}");
    assert_eq!(fs::read(&lut).unwrap(), cube.as_bytes());
    assert!(
        !f.project.join("luts").exists(),
        "refused MCP source published its absolute external LUT"
    );

    drop(editor_lock);
    let applied = n1_support::mcp_json(
        &f,
        "apply_timeline",
        json!({"project": f.project, "source": source}),
    );
    assert_eq!(applied["applied"], true, "{applied}");
    assert_eq!(applied["imported_luts"].as_array().unwrap().len(), 1, "{applied}");
    let owned = applied["imported_luts"][0]["path"].as_str().unwrap();
    assert!(f.project.join(owned).is_file(), "release retry did not publish LUT {owned}");
}

#[test]
fn media_list_and_ls_all_include_unused_and_missing_assets() {
    let f = Fixture::new();
    f.json(&[
        "media",
        "add",
        "$project",
        "still.png",
        "--id",
        "unused",
        "--copy",
    ]);
    f.json(&[
        "media",
        "add",
        "$project",
        "still.png",
        "--id",
        "missing",
        "--copy",
    ]);
    let list = f.json(&["media", "ls", "$project"]);
    let path = list["media"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == "missing")
        .unwrap()["path"]
        .as_str()
        .unwrap();
    fs::rename(path, f.path("moved.png")).unwrap();

    let default = f.json(&["media", "ls", "$project"]);
    for alias in ["ls", "list"] {
        assert_eq!(f.json(&["media", alias, "$project", "--all"]), default);
    }
    let rows = default["media"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    let row = |id: &str| rows.iter().find(|r| r["id"] == id).unwrap();
    assert_eq!(row("unused")["items"], 0);
    assert_eq!(row("unused")["exists"], true);
    assert_eq!(row("missing")["exists"], false);
}

#[test]
fn save_as_keeps_history_and_transcripts_in_a_deterministic_archive() {
    let f = Fixture::new();
    preview::stub_preview(&f);
    f.transcript();
    let original_transcript = fs::read(f.project.join("transcript.json")).unwrap();
    let (original, rev) = Project::load_revision(&f.project).unwrap();
    let mut changed = original.clone();
    let Content::Text { text, .. } = &mut changed.tracks[0].items[0].content else {
        panic!("expected the fixture title");
    };
    *text = "After the edit".into();
    let transcript =
        br#"[{"text":"Corrected","start":0.5,"end":0.75,"media":"source","src":[0.5,0.75]}]"#;
    save_with_history_and_sidecar_if_revision(
        &changed,
        &f.project,
        "Title and transcript",
        &rev,
        "transcript.json",
        transcript,
        Some(&original_transcript),
    )
    .unwrap();
    let history = f.json(&["history", "$project"]);
    f.write(
        "library/demo.plastic/.plastic/secret",
        "editor private state",
    );
    f.json(&["project", "save-as", "$project", "first.plasticproj"]);
    std::thread::sleep(std::time::Duration::from_secs(2));
    f.json(&["project", "save-as", "$project", "second.plasticproj"]);
    let archive = f.path("first.plasticproj");
    let bytes = fs::read(&archive).unwrap();
    assert_eq!(bytes, fs::read(f.path("second.plasticproj")).unwrap());

    let report = parse_json(&passed(open(&f, &archive)));
    assert_eq!(report["missing_media"], json!([]));
    let copy = Path::new(report["project"].as_str().unwrap());
    assert_ne!(copy, f.project);
    assert!(!copy.join(".plastic/secret").exists());
    assert_eq!(Project::load(copy).unwrap().tracks, changed.tracks);
    assert_eq!(fs::read(copy.join("transcript.json")).unwrap(), transcript);
    assert_eq!(f.json(&["history", copy.to_str().unwrap()]), history);
    f.json(&["undo", copy.to_str().unwrap()]);
    assert_eq!(Project::load(copy).unwrap().tracks, original.tracks);
    assert_eq!(
        fs::read(copy.join("transcript.json")).unwrap(),
        original_transcript
    );
    assert_eq!(Project::load(&f.project).unwrap().tracks, changed.tracks);
    assert_eq!(
        fs::read(f.project.join("transcript.json")).unwrap(),
        transcript
    );
    assert_eq!(fs::read(&archive).unwrap(), bytes);
    fs::write(copy.join("stub-stop"), "").unwrap();
}

#[test]
fn project_open_names_missing_sources_and_keeps_timeline_items() {
    let f = Fixture::new();
    preview::stub_preview(&f);
    let mut project = Project::load(&f.project).unwrap();
    let mut wide = project.media["source"].clone();
    wide.name = "Interview wide shot".into();
    wide.path = "missing-wide.mp4".into();
    project.media.insert("wide".into(), wide);
    let camera = project.media.get_mut("source").unwrap();
    camera.name = "Interview camera".into();
    camera.path = "missing-camera.mp4".into();
    let track = project
        .tracks
        .iter_mut()
        .find(|track| {
            track
                .items
                .iter()
                .any(|item| matches!(item.content, Content::Video { .. }))
        })
        .unwrap();
    let mut item = track
        .items
        .iter()
        .find(|item| matches!(item.content, Content::Video { .. }))
        .unwrap()
        .clone();
    item.id = "wide-clip".into();
    let Content::Video { media, .. } = &mut item.content else {
        unreachable!()
    };
    *media = "wide".into();
    track.items.push(item);

    let outside = f.path("outside.plastic");
    let archive = f.path("offline.plasticproj");
    project.save_new(&outside).unwrap();
    project.save(&f.project).unwrap();
    f.json(&[
        "project",
        "save-as",
        outside.to_str().unwrap(),
        archive.to_str().unwrap(),
    ]);
    let outside_bytes = fs::read(outside.join("project.json")).unwrap();
    let archive_bytes = fs::read(&archive).unwrap();

    for input in [&outside, &archive, &f.project] {
        let output = open(&f, input);
        let warnings = String::from_utf8_lossy(&output.stderr).into_owned();
        let report = parse_json(&passed(output));
        let copy = Path::new(report["project"].as_str().unwrap());
        assert_eq!(copy == input, input == &f.project);
        assert!(copy.starts_with(f.path("library")));
        let missing = report["missing_media"].as_array().unwrap();
        assert_eq!(missing.len(), 2);
        for (id, name, loose, packed) in [
            (
                "source",
                "Interview camera",
                "missing-camera.mp4",
                "media/source.mp4",
            ),
            (
                "wide",
                "Interview wide shot",
                "missing-wide.mp4",
                "media/wide.mp4",
            ),
        ] {
            let expected = if input == &archive { packed } else { loose };
            let row = missing.iter().find(|row| row["id"] == id).unwrap();
            assert_eq!(row["name"], name);
            assert_eq!(row["path"], expected);
            assert!(
                warnings
                    .lines()
                    .any(|line| line.starts_with("warning: missing media ")
                        && line.contains(name)
                        && line.contains(id)
                        && line.contains(expected)),
                "{warnings}"
            );
        }
        assert_eq!(Project::load(copy).unwrap().tracks, project.tracks);
        fs::write(copy.join("stub-stop"), "").unwrap();
    }
    assert_eq!(
        fs::read(outside.join("project.json")).unwrap(),
        outside_bytes
    );
    assert_eq!(fs::read(&archive).unwrap(), archive_bytes);
}

#[test]
fn mcp_download_media_extracts_a_video_from_a_page_and_registers_it_without_placement() {
    let f = Fixture::new();
    let downloader = passed(run(
        Command::new("/usr/bin/which")
            .env("HOME", f.path("home"))
            .env("PLASTIC_LIBRARY", f.path("library"))
            .arg("yt-dlp"),
        None,
    ));
    let server = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    server.set_nonblocking(true).unwrap();
    let page = format!("http://{}/watch", server.local_addr().unwrap());
    let video = fs::read(f.path("clip.mp4")).unwrap();
    let html =
        b"<!doctype html><title>Local clip</title><video controls src=\"/clip.mp4\"></video>";
    let (stop_tx, stop_rx) = mpsc::channel();
    let (report, routes) = thread::scope(|scope| {
        let stop = stop_tx;
        let video = &video;
        let fixture = scope.spawn(move || {
            let mut requests = Vec::new();
            loop {
                match server.accept() {
                    Ok((mut stream, _)) => {
                        stream.set_nonblocking(false).unwrap();
                        stream
                            .set_read_timeout(Some(Duration::from_secs(1)))
                            .unwrap();
                        stream
                            .set_write_timeout(Some(Duration::from_secs(1)))
                            .unwrap();
                        if let Some((request, _)) = support::read_http_headers(&stream) {
                            let path = request.split_ascii_whitespace().nth(1).unwrap();
                            let (mime, bytes): (&str, &[u8]) = if path == "/clip.mp4" {
                                ("video/mp4", video)
                            } else {
                                ("text/html", html)
                            };
                            write_http_fixture(
                                &mut stream,
                                mime,
                                bytes,
                                request.starts_with("HEAD "),
                            );
                            requests.push(request);
                        }
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        if stop_rx.recv_timeout(Duration::from_millis(10))
                            != Err(mpsc::RecvTimeoutError::Timeout)
                        {
                            break;
                        }
                    }
                    Err(err) => panic!("accept fixture request: {err}"),
                }
            }
            requests
        });
        let mut cli = f.command();
        cli.env("PLASTIC_YT_DLP", downloader.trim())
            .env("PLASTIC_MCP_TIMEOUT_SECS", "20");
        let reply = n1_support::mcp_call_with(
            cli,
            "download_media",
            json!({"project":f.project,"url":page}),
        );
        stop.send(()).unwrap();
        (reply, fixture.join().unwrap())
    });
    assert_eq!(report["isError"], false, "{report}");
    let added = parse_json(report["content"][0]["text"].as_str().unwrap());
    let listing = f.json(&["media", "ls", "$project"]);
    let media = listing["media"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == added["media"])
        .unwrap();
    let file = Path::new(media["path"].as_str().unwrap());
    assert!(file.starts_with(f.project.join("media")));
    assert_eq!(fs::read(file).unwrap(), video);
    assert_eq!(media["items"], 0);
    for (kind, expected) in [("poster", (320, 180)), ("waveform", (320, 64))] {
        let derivative = media["derivatives"][kind].as_str().unwrap();
        let (width, height, _) = support::png_pixels(&fs::read(derivative).unwrap());
        assert_eq!((width, height), expected, "{kind}");
    }
    assert!(
        routes.iter().any(|r| r.starts_with("GET /watch ")),
        "{routes:?}"
    );
    assert!(
        routes.iter().any(|r| r.starts_with("GET /clip.mp4 ")),
        "{routes:?}"
    );
}

fn write_http_fixture(stream: &mut TcpStream, mime: &str, bytes: &[u8], head: bool) {
    let result = write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        bytes.len()
    );
    if !head && result.is_ok() {
        // The extractor can close a probe connection before the body arrives.
        let _ = stream.write_all(bytes);
    }
}

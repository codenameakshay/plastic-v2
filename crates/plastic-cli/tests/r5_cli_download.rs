#[path = "../../../parity/contracts/support.rs"]
mod support;

use std::{fs, os::unix::fs::PermissionsExt};
use support::{Fixture, parse_json, passed};

#[test]
fn downloads_to_the_working_directory_without_replacing_existing_files() {
    let f = Fixture::new();
    f.write("upstream/take.mp4", "source bytes");
    f.write("take.mp4", "earlier download");
    let url = format!("file://{}", f.path("upstream/take.mp4").display());

    for (args, expected) in [
        (vec![url.as_str()], "take-2.mp4"),
        (vec![url.as_str(), "--out", "stash"], "stash/take.mp4"),
        (vec![url.as_str(), "--out", "named.mp4"], "named.mp4"),
    ] {
        let mut command = vec!["download"];
        command.extend(args);
        let report = f.json(&command);
        let path = report["downloads"][0]["path"].as_str().unwrap();
        assert_eq!(f.dir.0.join(path), f.path(expected));
        assert_eq!(fs::read(f.path(expected)).unwrap(), b"source bytes");
    }
    assert_eq!(fs::read(f.path("take.mp4")).unwrap(), b"earlier download");
    assert!(!f.path("downloads").exists());

    f.write("upstream with spaces/take two.mp4", "source bytes");
    let url = format!(
        "file://{}",
        f.path("upstream with spaces/take two.mp4").display()
    );
    let report = f.json(&["download", &url, "--out", "output folder/named file.mp4"]);
    assert_eq!(report["files"][0], "output folder/named file.mp4");
    let report = f.json(&["download", &url.replace(' ', "%20")]);
    assert_eq!(report["files"][0], f.path("take two.mp4").to_str().unwrap());
    for path in ["output folder/named file.mp4", "take two.mp4"] {
        assert_eq!(fs::read(f.path(path)).unwrap(), b"source bytes");
    }
    let refused = f.output(&["download", &url, "--out", "named.mp4"], None);
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("create named.mp4"));
    assert_eq!(fs::read(f.path("named.mp4")).unwrap(), b"source bytes");

    let guide = f.output(&["docs", "download"], None);
    assert!(guide.status.success(), "{guide:?}");
    assert_eq!(
        guide.stdout,
        include_bytes!("../../../skills/plastic/commands/download.md")
    );
}

#[test]
fn playlist_downloads_number_collisions_and_respect_out_directory() {
    let f = Fixture::new();
    f.write("Playlist video [v1].mp4", "old video");
    f.write("fixture yt-dlp", r#"#!/usr/bin/env node
const fs = require('node:fs');
const path = require('node:path');
const args = process.argv.slice(2);
const arg = flag => args[args.indexOf(flag) + 1];
if (!args.includes('--no-playlist') || arg('--playlist-items') !== '1'
    || args.at(-1) !== 'https://example.invalid/playlist?list=one&sort=recent') process.exit(2);
const filepath = path.join(path.dirname(arg('-o')), 'Playlist video [v1].mp4');
try { fs.writeFileSync(filepath, 'new video', {flag: 'wx'}); }
catch (error) { if (error.code !== 'EEXIST' || !args.includes('--no-overwrites')) throw error; }
console.log(JSON.stringify({ filepath, extractor_key: 'Fixture', title: 'Playlist video', duration: 1 }));
"#);
    fs::set_permissions(f.path("fixture yt-dlp"), fs::Permissions::from_mode(0o700)).unwrap();
    let playlist = |extra: &[&str]| {
        parse_json(&passed(
            f.command()
                .env("PLASTIC_YT_DLP", f.path("fixture yt-dlp"))
                .args([
                    "--json",
                    "download",
                    "https://example.invalid/playlist?list=one&sort=recent",
                ])
                .args(extra)
                .output()
                .unwrap(),
        ))
    };
    let report = playlist(&[]);
    assert_eq!(
        report["files"][0],
        f.path("Playlist video [v1]-2.mp4").to_str().unwrap()
    );
    assert_eq!(report["downloads"][0]["title"], "Playlist video");
    assert_eq!(
        fs::read(f.path("Playlist video [v1].mp4")).unwrap(),
        b"old video"
    );
    assert_eq!(
        fs::read(f.path("Playlist video [v1]-2.mp4")).unwrap(),
        b"new video"
    );
    let report = playlist(&["--out", "playlist folder"]);
    assert_eq!(
        report["files"][0],
        "playlist folder/Playlist video [v1].mp4"
    );
    assert_eq!(
        fs::read(f.path("playlist folder/Playlist video [v1].mp4")).unwrap(),
        b"new video"
    );
}

#[test]
fn one_bad_link_does_not_stop_the_rest_of_the_batch() {
    let f = Fixture::new();
    f.write("upstream/one.mp4", "first");
    f.write("upstream/two.mp4", "second");
    let url = |name: &str| format!("file://{}", f.path(&format!("upstream/{name}")).display());
    let (one, gone, two) = (url("one.mp4"), url("gone.mp4"), url("two.mp4"));

    let mixed = f.output(&["--json", "download", &one, &gone, &two, "--out", "got"], None);
    assert!(mixed.status.success(), "{mixed:?}");
    let report = parse_json(&String::from_utf8_lossy(&mixed.stdout));
    assert_eq!(report["ok"], true, "{report}");
    assert_eq!(report["files"].as_array().unwrap().len(), 2, "{report}");
    let results = report["results"].as_array().unwrap();
    assert_eq!(results.iter().map(|r| r["ok"].as_bool().unwrap()).collect::<Vec<_>>(), [true, false, true]);
    assert_eq!(report["failed"][0]["url"], gone.as_str());
    assert!(report["failed"][0]["error"].as_str().is_some_and(|e| !e.is_empty()), "{report}");
    assert!(String::from_utf8_lossy(&mixed.stderr).contains(&gone));
    assert_eq!(fs::read(f.path("got/two.mp4")).unwrap(), b"second");

    let all = f.output(&["--json", "download", &gone, &url("also-gone.mp4"), "--out", "got2"], None);
    assert!(!all.status.success());
    let report = parse_json(&String::from_utf8_lossy(&all.stdout));
    assert_eq!(report["ok"], false, "{report}");
    assert_eq!(report["failed"].as_array().unwrap().len(), 2, "{report}");
}

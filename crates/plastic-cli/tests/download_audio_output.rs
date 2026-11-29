#[path = "../../../parity/contracts/support.rs"]
mod support;

use serde_json::json;
use std::{fs, os::unix::fs::PermissionsExt};
use support::{Fixture, HttpFixture, ffprobe, parse_json, passed, run};

#[test]
fn audio_only_names_the_actual_container_and_keeps_explicit_mp3() {
    let f = Fixture::new();
    let http = HttpFixture::new();
    let url = http.expand("$url/clip.mp4");
    let args = |out| ["download", url.as_str(), "--audio-only", "--out", out];
    for (requested, actual, codec) in [
        ("talk.mp4", "talk.m4a", "aac"),
        ("speech.mp3", "speech.mp3", "mp3"),
    ] {
        let result = f.json(&args(requested));
        assert_eq!(result["files"], json!([actual]));
        let got = ffprobe(&f.path(actual));
        let streams = got["streams"].as_array().unwrap();
        assert_eq!(streams.len(), 1, "{got}");
        assert_eq!(streams[0]["codec_type"], "audio");
        assert_eq!(streams[0]["codec_name"], codec);
    }

    assert!(!f.path("talk.mp4").exists());
    let saved = fs::read(f.path("talk.m4a")).unwrap();
    let collided = f.output(&args("talk.mp4"), None);
    assert!(!collided.status.success());
    let error = String::from_utf8_lossy(&collided.stderr);
    assert!(error.contains("create talk.m4a"), "{error}");
    assert_eq!(fs::read(f.path("talk.m4a")).unwrap(), saved);
}

#[test]
fn audio_directory_download_publishes_without_clobbering_or_leaving_partials() {
    let f = Fixture::new();
    f.write("downloads/Speech [abc].m4a", "existing audio");
    f.write("downloads/unrelated.part", "another process's partial");
    let versions = r#"#!/bin/sh
set -eu
trap 'echo "yt-dlp fixture failed" >&2' EXIT
for arg do
    case "$arg" in
        --version) trap - EXIT; echo 2026.01.02; exit ;;
        *'%(title)'*) dir=${arg%/*} ;;
    esac
done
out="$dir/Speech [abc].m4a"
if [ "$arg" = https://example.invalid/interrupted ]; then
    printf 'unfinished' > "$out.part"
    trap - EXIT
    echo 'fixture: interrupted audio download' >&2
    exit 3
fi
if [ ! -f "$out" ]; then printf 'new audio' > "$out"; fi
trap - EXIT
printf '%s\n' "$out"
"#;
    let bin = "home/Library/Application Support/plastic/bin/yt-dlp";
    f.write(bin, versions);
    fs::set_permissions(f.path(bin), fs::Permissions::from_mode(0o755)).unwrap();
    let download = |url| run(f.command().args(["--json", "download", url, "--audio-only", "--out", "downloads"]), None);
    let failed = download("https://example.invalid/interrupted");
    assert!(!failed.status.success());
    assert!(String::from_utf8_lossy(&failed.stderr).contains("fixture: interrupted audio download"));
    assert_eq!(fs::read_dir(f.path("downloads")).unwrap().count(), 2);

    let result = parse_json(&passed(download("https://example.invalid/speech")));
    assert_eq!(result["files"], json!(["downloads/Speech [abc]-2.m4a"]));
    assert_eq!(fs::read(f.path("downloads/Speech [abc]-2.m4a")).unwrap(), b"new audio");
    assert_eq!(fs::read(f.path("downloads/Speech [abc].m4a")).unwrap(), b"existing audio");
    assert_eq!(fs::read(f.path("downloads/unrelated.part")).unwrap(), b"another process's partial");
}

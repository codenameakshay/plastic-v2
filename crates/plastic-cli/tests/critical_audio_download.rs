#[path = "../../../parity/contracts/support.rs"]
mod support;

use sha2::{Digest, Sha256};
use std::{fs, os::unix::fs::PermissionsExt, path::PathBuf};
use support::{Fixture, HttpFixture, ffprobe, parse_json, passed, run};

fn on_path(name: &str) -> PathBuf {
    std::env::split_paths(&std::env::var_os("PATH").unwrap())
        .map(|dir| dir.join(name))
        .find(|file| file.is_file())
        .unwrap_or_else(|| panic!("install {name} to run this contract"))
        .canonicalize()
        .unwrap()
}

#[test]
fn bootstraps_and_updates_managed_downloader_with_checksums() {
    let f = Fixture::new();
    let http = HttpFixture::new();
    let yt_dlp = on_path("yt-dlp");
    fs::create_dir(f.path("bin")).unwrap();
    for name in ["ffmpeg", "ffprobe"] {
        std::os::unix::fs::symlink(on_path(name), f.path(&format!("bin/{name}"))).unwrap();
    }
    // Only the release transport is faked. The installed executable delegates
    // downloads to real yt-dlp against the local HTTP media fixture.
    let curl = r#"#!/bin/sh
set -eu
[ "$1" = -q ]
for url do :; done
printf '%s\n' "$url" >> "$PLASTIC_TEST_REQUESTS"
case "$url" in
  https://github.com/yt-dlp/yt-dlp/releases/latest)
    printf 'https://github.com/yt-dlp/yt-dlp/releases/tag/%s' "$PLASTIC_TEST_TAG" ;;
  https://github.com/yt-dlp/yt-dlp/releases/download/"$PLASTIC_TEST_TAG"/SHA2-256SUMS)
    /bin/cat "$PLASTIC_TEST_RELEASE/SHA2-256SUMS" ;;
  https://github.com/yt-dlp/yt-dlp/releases/download/"$PLASTIC_TEST_TAG"/yt-dlp_macos)
    /bin/cat "$PLASTIC_TEST_RELEASE/yt-dlp_macos" ;;
  *) echo "unexpected download: $url" >&2; exit 17 ;;
esac
"#;
    f.write("bin/curl", curl);
    fs::set_permissions(f.path("bin/curl"), fs::Permissions::from_mode(0o755)).unwrap();
    let release = |tag: &str, corrupt: bool| {
        let payload = format!(
            r#"#!/bin/sh
set -eu
if [ "$1" = --ignore-config ] && [ "$2" = --version ]; then echo {tag}; exit; fi
printf '%s\n' {tag} >> "$PLASTIC_TEST_EXECUTIONS"
exec "$PLASTIC_TEST_YTDLP" "$@"
"#
        );
        let hash = if corrupt {
            "0".repeat(64)
        } else {
            hex::encode(Sha256::digest(&payload))
        };
        f.write(&format!("{tag}/yt-dlp_macos"), &payload);
        f.write(
            &format!("{tag}/SHA2-256SUMS"),
            &format!("{hash}  yt-dlp_macos\n"),
        );
    };
    let run_cli = |tag: &str, args: &[&str]| {
        run(
            f.command()
                .args(["--json", "download"])
                .args(args)
                .env("PATH", f.path("bin"))
                .env("NO_PROXY", "127.0.0.1")
                .env("PLASTIC_TEST_TAG", tag)
                .env("PLASTIC_TEST_RELEASE", f.path(tag))
                .env("PLASTIC_TEST_YTDLP", &yt_dlp)
                .env("PLASTIC_TEST_REQUESTS", f.path("requests"))
                .env("PLASTIC_TEST_EXECUTIONS", f.path("executions")),
            None,
        )
    };
    let managed = f.path("home/Library/Application Support/plastic/bin/yt-dlp");
    assert!(!managed.exists());
    release("2026.01.01", false);
    let url = http.expand("$url/clip.mp4");
    let files = parse_json(&passed(run_cli(
        "2026.01.01",
        &[&url, "--audio-only", "--out", "first"],
    )));
    let actual = f.path(files["files"][0].as_str().unwrap());
    let probe = ffprobe(&actual);
    assert_eq!(probe["streams"].as_array().unwrap().len(), 1);
    assert_eq!(probe["streams"][0]["codec_name"], "aac");
    assert_eq!(
        fs::read_to_string(f.path("executions")).unwrap(),
        "2026.01.01\n"
    );
    assert_eq!(
        fs::read(&managed).unwrap(),
        fs::read(f.path("2026.01.01/yt-dlp_macos")).unwrap()
    );

    release("2026.01.02", false);
    let updated = parse_json(&passed(run_cli("2026.01.02", &["--update"])));
    assert_eq!(updated["version"], "2026.01.02");
    assert_eq!(updated["yt_dlp"], managed.to_str().unwrap());
    let good = fs::read(&managed).unwrap();
    assert_eq!(good, fs::read(f.path("2026.01.02/yt-dlp_macos")).unwrap());
    release("2026.01.03", true);
    let failed = run_cli("2026.01.03", &["--update", &url]);
    assert!(!failed.status.success());
    assert!(String::from_utf8_lossy(&failed.stderr).contains("checksum mismatch"));
    assert!(
        !f.path("clip-2.mp4").exists(),
        "failed update must not download"
    );
    assert_eq!(fs::read(&managed).unwrap(), good);

    let _ = passed(run_cli(
        "2026.01.03",
        &[&url, "--audio-only", "--out", "second"],
    ));
    assert_eq!(
        fs::read_to_string(f.path("executions")).unwrap(),
        "2026.01.01\n2026.01.02\n"
    );
    assert_eq!(
        fs::read_to_string(f.path("requests"))
            .unwrap()
            .lines()
            .count(),
        9
    );
}

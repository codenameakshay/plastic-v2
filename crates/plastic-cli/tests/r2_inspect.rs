#[path = "../../../parity/contracts/support.rs"]
mod support;

use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use support::{Fixture, Scratch, parse_json, passed};

fn executable(path: &Path, body: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, body).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
}

fn path_with(first: &Path) -> std::ffi::OsString {
    std::env::join_paths(
        std::iter::once(first.to_owned()).chain(
            std::env::var_os("PATH")
                .iter()
                .flat_map(std::env::split_paths),
        ),
    )
    .unwrap()
}

fn command(dir: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_plastic"));
    cmd.current_dir(dir)
        .env("HOME", dir)
        .env("TMPDIR", dir)
        .env("PLASTIC_LIBRARY", dir.join("library"))
        .env("PLASTIC_HOME", support::repo())
        .env("PLASTIC_CODE_CACHE", dir.join("code-cache"))
        .env_remove("PLASTIC_CHROME")
        .env_remove("PLAYWRIGHT_BROWSERS_PATH");
    cmd
}

#[test]
fn doctor_probes_versions_and_the_selected_browser_without_installing() {
    let scratch = Scratch::new();
    let dir = &scratch.0;
    let bin = dir.join("versions");
    executable(
        &bin.join("ffmpeg"),
        "#!/bin/sh\n[ \"$*\" = '-nostdin -version' ] || exit 2\nprintf 'ffmpeg version 9.8.7\\n'",
    );
    executable(
        &bin.join("ffprobe"),
        "#!/bin/sh\n[ \"$*\" = '-version' ] || exit 2\nprintf 'ffprobe version 6.5.4\\n'",
    );
    let browser = dir.join("my browser");
    executable(&browser, "#!/bin/sh\nexit 99");
    let cache = dir.join("missing browser cache");
    let get = |browser: &Path| {
        let out = command(dir)
            .env("PATH", path_with(&bin))
            .env("PLASTIC_CHROME", browser)
            .env("PLAYWRIGHT_BROWSERS_PATH", &cache)
            .args(["doctor", "--json"])
            .output()
            .unwrap();
        assert_eq!(
            out.status.code(),
            Some(1),
            "no Whisper model in the test home: {out:?}"
        );
        parse_json(std::str::from_utf8(&out.stdout).unwrap())
    };
    let report = get(&browser);
    assert_eq!(report["tool_versions"]["ffmpeg"], "ffmpeg version 9.8.7");
    assert_eq!(report["tool_versions"]["ffprobe"], "ffprobe version 6.5.4");
    assert_eq!(report["tools"]["ffmpeg"], json!(bin.join("ffmpeg")));
    assert_eq!(
        report["chromium"],
        json!({
            "source":"override", "path":browser, "present":true, "revision":null
        })
    );
    let broken = get(&dir.join("absent"));
    assert_eq!(broken["chromium"]["present"], false);
    assert!(
        broken["chromium"]["fix"]
            .as_str()
            .unwrap()
            .contains("PLASTIC_CHROME")
    );
    assert!(!cache.exists(), "doctor started a browser install");
}

#[test]
fn capture_uses_doctors_browser_and_reports_truncation() {
    use std::io::Write;
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread;
    use std::time::Duration;

    let scratch = Scratch::new();
    let dir = &scratch.0;
    let browser = dir.join("capture browser");
    let selected = plastic_media::code::chrome_path();
    assert!(selected.is_file(), "set PLASTIC_CHROME to the proof browser");
    executable(&browser, "#!/bin/sh\nprintf 'launched\\n' >> \"$LAUNCH_STAMP\"\nexec \"$REAL_BROWSER\" \"$@\"");
    let stamp = dir.join("launch");
    let doctor = command(dir).env("PLASTIC_CHROME", &browser).args(["--json", "doctor"]).output().unwrap();
    let report = parse_json(std::str::from_utf8(&doctor.stdout).unwrap());
    assert_eq!(report["chromium"]["source"], "override");
    assert_eq!(report["chromium"]["path"], json!(browser));
    assert!(!stamp.exists());

    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let stop = AtomicBool::new(false);
    let output = thread::scope(|scope| {
        let stop_server = &stop;
        scope.spawn(move || {
            while !stop_server.load(Ordering::Relaxed) {
                let Ok((mut stream, _)) = listener.accept() else {
                    thread::sleep(Duration::from_millis(5));
                    continue;
                };
                stream.set_nonblocking(false).unwrap();
                stream.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
                if support::read_http_headers(&stream).is_some() {
                    let html = "<!doctype html><title>Tall fixture</title><body style='margin:0;height:17000px;background:red'>";
                    let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{html}", html.len());
                }
            }
        });
        let output = command(dir).env("PLASTIC_CHROME", &browser)
            .env("LAUNCH_STAMP", &stamp).env("REAL_BROWSER", &selected)
            .args(["--json", "capture", &url, "--out", "tall.png", "--full-page", "--width", "32", "--height", "4096", "--scale", "2"])
            .output();
        stop.store(true, Ordering::Relaxed);
        output.unwrap()
    });
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    let report = parse_json(&passed(output));
    assert_eq!(report["height"], 16384);
    assert_eq!(report["scale"], 1);
    assert_eq!(report["warning"], "page truncated at 16384 CSS pixels");
    assert!(stderr.contains(report["warning"].as_str().unwrap()), "{stderr}");
    assert_eq!(fs::read_to_string(stamp).unwrap(), "launched\n");
    let (w, h, bytes) = support::png_pixels(&fs::read(dir.join("tall.png")).unwrap());
    assert_eq!((w, h), (32, 16384));
    assert_eq!(&bytes[..3], &[255, 0, 0]);
}

#[test]
fn verify_guide_matches_the_reported_checks_and_caption_edges() {
    let f = Fixture::new();
    let docs = passed(f.output(&["docs", "verify"], None));
    for phrase in [
        "Text collisions",
        "legibility check",
        "b-roll check",
        "music check",
        "Unused code media",
        "extends beyond an edge",
        "entirely outside",
        "`findings`",
    ] {
        assert!(docs.contains(phrase), "missing {phrase}: {docs}");
    }
    f.write("checks.tsx", r#"<timeline aspect="16:9">
        <track id="captions" kind="caption">
            <caption id="edge" start={0} end={0.5} captionText="Clipped words" captionPosition="center" transform={{x:78}} />
            <caption id="outside" start={0.5} end={1} captionText="Outside" captionPosition="center" transform={{x:5000}} />
        </track>
        <track id="main"><clip id="picture" src="source" start={0} end={2} /></track>
        <track id="bed" name="BGM" kind="audio"><audio id="music" src="source" start={0} end={3} /></track>
        <track id="dialogue" kind="audio"><audio id="voice" src="source" start={1} end={4} /></track>
    </timeline>"#);
    f.json(&["source", "apply", "$project", "checks.tsx"]);
    let saved = fs::read(f.project.join("project.json")).unwrap();
    let report = f.json(&["verify", "$project"]);
    assert_eq!(report["ok"], true);
    for message in [
        "caption edge extends beyond the canvas",
        "caption outside is outside the canvas",
        "music extends beyond the picture from 2.000s to 3.000s",
    ] {
        assert!(
            report["findings"].as_array().unwrap().iter().any(|row| {
                row["message"] == message && row["severity"] == "warning" && row["fix"].is_string()
            }),
            "{message}: {report}"
        );
    }
    assert_eq!(fs::read(f.project.join("project.json")).unwrap(), saved);
}

#[test]
fn download_keeps_one_entry_and_reports_site_title_and_duration() {
    let f = Fixture::new();
    let managed = f.path("home/Library/Application Support/plastic/bin/yt-dlp");
    executable(
        &managed,
        r#"#!/usr/bin/env node
const fs = require("node:fs");
const args = process.argv.slice(2);
const arg = name => args[args.indexOf(name) + 1];
if (args.includes("--version")) { console.log("2026.11.21"); process.exit(0); }
if (!args.includes("--no-playlist") || arg("--playlist-items") !== "1"
    || arg("--print") !== "after_move:%(.{filepath,extractor_key,title,duration})j") process.exit(2);
const filepath = require("node:path").join(require("node:path").dirname(arg("-o")), "site video.mp4");
fs.copyFileSync("clip.mp4", filepath);
console.log(JSON.stringify({filepath, extractor_key:"Fixture", title:'A "quoted" title', duration:3.25}));
"#,
    );
    let bin = f.path("fixture bin");
    executable(
        &bin.join("yt-dlp"),
        "#!/bin/sh\ncase \" $* \" in *' --version '*) echo 2026.11.21; exit 0;; esac\necho 'unused fallback downloader' >&2\nexit 91",
    );
    let report = parse_json(&passed(
        f.command()
            .env("PATH", path_with(&bin))
            .env_remove("PLASTIC_YT_DLP")
            .args([
                "--json", "download", "https://example.invalid/playlist?list=one&sort=old",
                "--out", "renamed.mp4",
            ])
            .output()
            .unwrap(),
    ));
    assert_eq!(report["files"], json!(["renamed.mp4"]));
    assert_eq!(
        report["downloads"],
        json!([{
            "path":"renamed.mp4", "site":"Fixture", "title":"A \"quoted\" title", "duration":3.25
        }])
    );
    assert_eq!(
        fs::read(f.path("renamed.mp4")).unwrap(),
        fs::read(f.path("clip.mp4")).unwrap()
    );

    let url = format!("file://{}", f.path("clip.mp4").display());
    let direct = f.json(&["download", &url, "--out", "copies"]);
    let row = &direct["downloads"][0];
    assert_eq!(row["path"], "copies/clip.mp4");
    assert_eq!(row["title"], "clip");
    assert_eq!(row["site"], "file");
    assert!(row["duration"].as_f64().unwrap() > 0.0, "{row}");
    let guide = passed(f.output(&["docs", "download"], None));
    assert!(
        guide.contains("A playlist link downloads its first entry.")
            && guide.contains("`downloads` report")
    );
    let override_path = f.path("override yt-dlp");
    fs::rename(&managed, &override_path).unwrap();
    executable(&managed, "#!/bin/sh\nexit 42");
    let override_report = parse_json(&passed(
        f.command()
            .env("PLASTIC_YT_DLP", &override_path)
            .args(["--json", "download", "https://example.invalid/watch", "--out", "override.mp4"])
            .output()
            .unwrap(),
    ));
    assert_eq!(override_report["downloads"][0]["path"], "override.mp4");
    assert_eq!(override_report["downloads"][0]["title"], "A \"quoted\" title");
    assert!(guide.contains("PLASTIC_YT_DLP"));
}

#[test]
fn download_refreshes_only_a_stale_managed_extractor_and_retries_once() {
    use sha2::{Digest, Sha256};
    let f = Fixture::new();
    let managed = f.path("home/Library/Application Support/plastic/bin/yt-dlp");
    let bin = f.path("fixture-bin");
    let old = r#"#!/bin/sh
if [ "$2" = --version ]; then echo 2025.12.31; exit 0; fi
printf 'old\n' >> "$TRACE"
printf 'ERROR: %s\n' "$EXTRACTOR_ERROR" >&2
exit 1
"#;
    let fresh = r#"#!/bin/sh
if [ "$2" = --version ]; then echo 2026.01.01; exit 0; fi
printf 'new\n' >> "$TRACE"
if [ "$RETRY_FAILS" = yes ]; then
    printf 'ERROR: failed to extract after refresh\n' >&2
    exit 1
fi
for arg do
    case "$arg" in *'%(title)'*) dir=${arg%/*} ;; esac
done
/bin/cp clip.mp4 "$dir/refreshed.mp4"
printf '{"filepath":"%s","extractor_key":"Fixture","title":"Refreshed","duration":3}\n' "$dir/refreshed.mp4"
"#;
    fs::write(f.path("release"), fresh).unwrap();
    let digest = Sha256::digest(fresh.as_bytes()).iter().map(|b| format!("{b:02x}")).collect::<String>();
    fs::write(f.path("sums"), format!("{digest}  yt-dlp_macos\n")).unwrap();
    executable(&bin.join("curl"), r#"#!/bin/sh
for url do :; done
case "$url" in
    */latest) printf 'latest\n' >> "$TRACE"; printf 'https://github.com/yt-dlp/yt-dlp/releases/tag/%s' "$LATEST_TAG";;
    */2026.01.01/SHA2-256SUMS) printf 'checksum\n' >> "$TRACE"; /bin/cat sums;;
    */2026.01.01/yt-dlp_macos) printf 'asset\n' >> "$TRACE"; /bin/cat release;;
    *) exit 77;;
esac
"#);
    let trace = f.path("trace");
    let run = |err: &str, latest: &str, explicit: bool, retry_fails: bool| {
        executable(&managed, old);
        fs::write(&trace, "").unwrap();
        let mut cmd = f.command();
        cmd.env("PATH", path_with(&bin)).env("TRACE", &trace)
            .env("EXTRACTOR_ERROR", err).env("LATEST_TAG", latest).env_remove("PLASTIC_YT_DLP");
        if explicit {
            cmd.env("PLASTIC_YT_DLP", &managed);
        }
        if retry_fails {
            cmd.env("RETRY_FAILS", "yes");
        }
        let output = cmd.args(["--json", "download", "https://example.invalid/watch", "--out", "."]).output().unwrap();
        (output, fs::read_to_string(&trace).unwrap())
    };
    let (ok, calls) = run("Unable to extract signature", "2026.01.01", false, false);
    let report = parse_json(&passed(ok));
    assert_eq!(report["downloads"][0]["title"], "Refreshed");
    assert_eq!(calls, "old\nlatest\nchecksum\nasset\nnew\n");
    assert_eq!(fs::read_to_string(&managed).unwrap(), fresh);
    assert_eq!(fs::read(f.path("refreshed.mp4")).unwrap(), fs::read(f.path("clip.mp4")).unwrap());
    for (err, latest, explicit, retry_fails, expected) in [
        ("Unable to extract; sign in with cookies", "2026.01.01", false, false, "old\n"),
        ("HTTP Error 503", "2026.01.01", false, false, "old\n"),
        ("Unable to extract player response: [Errno 60] Operation timed out", "2026.01.01", false, false, "old\n"),
        ("Failed to extract signature: HTTP Error 503", "2026.01.01", false, false, "old\n"),
        ("Unable to extract", "2026.01.01", true, false, "old\n"),
        ("Unable to extract", "2025.12.31", false, false, "old\nlatest\n"),
        ("Unable to extract", "2026.01.01", false, true, "old\nlatest\nchecksum\nasset\nnew\n"),
    ] {
        let (failed, calls) = run(err, latest, explicit, retry_fails);
        assert_eq!(failed.status.code(), Some(1), "{failed:?}");
        assert_eq!(calls, expected, "{err}");
        assert_eq!(fs::read_to_string(&managed).unwrap(), if retry_fails { fresh } else { old });
        if retry_fails {
            assert!(String::from_utf8_lossy(&failed.stderr).contains("failed to extract after refresh"));
        }
    }
    fs::write(f.path("sums"), format!("{}  yt-dlp_macos\n", "0".repeat(64))).unwrap();
    let (failed, calls) = run("Unable to extract signature", "2026.01.01", false, false);
    assert_eq!(failed.status.code(), Some(1), "{failed:?}");
    assert_eq!(calls, "old\nlatest\nchecksum\nasset\n");
    assert!(String::from_utf8_lossy(&failed.stderr).contains("checksum mismatch"));
    assert_eq!(fs::read_to_string(&managed).unwrap(), old);
}

#[test]
fn still_matte_and_cutout_use_the_still_helper_and_bundle_media() {
    let f = Fixture::new();
    let tools = f.path("fixture tools");
    fs::create_dir_all(tools.join("tools/matte")).unwrap();
    fs::write(tools.join("tools/matte/matte.swift"), "fixture source").unwrap();
    let worker = tools.join("worker");
    executable(
        &worker,
        r#"#!/usr/bin/env node
const [input, from, to, w, h] = process.argv.slice(2);
const {PLASTIC_MATTE_STILL: still, MATTE_TRACE: trace} = process.env;
if (still !== "1" && still !== "0") process.exit(2);
const width = Number(w);
const buffer = Buffer.from(Array.from({length: width * Number(h)}, (_, i) =>
    still === "0" || i % width < width / 3 ? 0 : i % width < width / 2 ? 128 : 255));
require("node:fs").appendFileSync(trace, JSON.stringify({input, still})+"\n");
process.stdout.write(buffer);
process.stderr.write(`first ${from} frames 1 subjects ${still}\n`);
"#,
    );
    let bin = tools.join("bin");
    executable(
        &bin.join("swiftc"),
        r#"#!/bin/sh
set -eu
while [ "$1" != -o ]; do shift; done
/bin/cp "$FIXTURE_WORKER" "$2"
"#,
    );
    f.json(&["media", "add", "$project", "still.png"]);
    let invoke = |args: &[&str]| -> Output {
        f.command()
            .env("PATH", path_with(&bin))
            .env("PLASTIC_HOME", &tools)
            .env("FIXTURE_WORKER", &worker)
            .env("MATTE_TRACE", f.path("trace"))
            .env("PLASTIC_MATTE_STILL", "unexpected inherited value")
            .arg("--json")
            .args(args)
            .output()
            .unwrap()
    };
    let project = f.project.to_str().unwrap();
    let run = |args: &[&str]| parse_json(&passed(invoke(args)));
    let m = run(&["media", "matte", project, "still", "--out", "mask.png"]);
    let cutout = run(&["media", "cutout", project, "still", "--out", "cut.png"]);
    let cached = run(&["media", "cutout", project, "still", "--out", "cached.png"]);
    assert_eq!(m["frames"], 1);
    assert_eq!(cutout["cached"], false);
    assert_eq!(cached["cached"], true);
    let source = PathBuf::from(cutout["source"].as_str().unwrap());
    assert!(
        source
            .canonicalize()
            .unwrap()
            .starts_with(f.project.canonicalize().unwrap()),
        "{cutout}"
    );
    assert_eq!(
        fs::read(source).unwrap(),
        fs::read(f.path("still.png")).unwrap()
    );
    assert_eq!(
        fs::read(f.path("cut.png")).unwrap(),
        fs::read(f.path("cached.png")).unwrap()
    );
    let (_, _, rgba) = support::png_pixels(&fs::read(f.path("cut.png")).unwrap());
    let alpha = |f: fn(u8) -> bool| rgba.as_chunks::<4>().0.iter().any(|p| f(p[3]));
    assert!(alpha(|a| a == 0) && alpha(|a| a == 255) && alpha(|a| (110..150).contains(&a)));
    let video = run(&[
        "media",
        "matte",
        project,
        "source",
        "--from",
        "0",
        "--to",
        "0.001",
        "--out",
        "video.mkv",
    ]);
    assert_eq!(video["frames"], 1);
    let trace = fs::read_to_string(f.path("trace")).unwrap();
    assert_eq!(
        trace
            .lines()
            .map(parse_json)
            .map(|v| v["still"].clone())
            .collect::<Vec<Value>>(),
        [json!("1"), json!("1"), json!("0")]
    );
}

#[test]
fn still_cutout_keeps_a_non_person_subject_and_its_soft_edges() {
    let f = Fixture::new();
    const W: usize = 320;
    const H: usize = 180;
    let mut ppm = format!("P6\n{W} {H}\n255\n").into_bytes();
    for y in 0..H {
        for x in 0..W {
            let (x, y) = (x as f64, y as f64);
            let ellipse = |cx, cy, rx, ry| f64::hypot((x - cx) / rx, (y - cy) / ry);
            let body = ellipse(135., 91., 40., 52.).min(ellipse(179., 93., 40., 54.));
            let shine = (-ellipse(133., 61., 15., 21.).powi(2)).exp();
            let stem = x - (y - 52.) / 4.;
            let color = if (150. ..156.).contains(&stem) && (27. ..52.).contains(&y) {
                [72, 37, 13]
            } else if ellipse(171. + (88. - y) * 0.4, 37., 25., 9.) < 1. {
                [52, 111, 21]
            } else if body < 1. {
                [
                    (132. + 60. * (1. - body) + 56. * shine).round() as u8,
                    (15. + 50. * shine).round() as u8,
                    (26. + 45. * shine).round() as u8,
                ]
            } else {
                [57, 123, 176]
            };
            ppm.extend_from_slice(&color);
        }
    }
    fs::write(f.path("apple.ppm"), ppm).unwrap();
    passed(
        Command::new("ffmpeg")
            .current_dir(&f.dir.0)
            .args([
                "-nostdin",
                "-v",
                "error",
                "-i",
                "apple.ppm",
                "-threads",
                "1",
                "apple.png",
            ])
            .output()
            .unwrap(),
    );
    f.json(&["media", "add", "$project", "apple.png"]);
    let mask = f.json(&["media", "matte", "$project", "apple", "--out", "mask.png"]);
    let cut = f.json(&[
        "media",
        "cutout",
        "$project",
        "apple",
        "--out",
        "apple-cut.png",
    ]);
    assert_eq!(mask["frames"], 1);
    assert_eq!(cut["frames"], 1);
    let rgba = |file: &str| {
        let out = Command::new("ffmpeg")
            .current_dir(&f.dir.0)
            .args([
                "-nostdin", "-v", "error", "-i", file, "-pix_fmt", "rgba", "-f", "rawvideo", "-",
            ])
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        assert_eq!(out.stdout.len(), W * H * 4);
        out.stdout
    };
    let (mask, cut, original) = (rgba("mask.png"), rgba("apple-cut.png"), rgba("apple.png"));
    let center = (90 * W + 155) * 4;
    let bg = (20 * W + 20) * 4;
    assert!(mask[center] >= 235 && mask[bg] <= 5);
    assert!(cut[center + 3] >= 235 && cut[bg + 3] <= 5);
    assert_eq!(&cut[center..center + 3], &original[center..center + 3]);
    assert!(
        (8_000..16_000).contains(
            &cut.as_chunks::<4>()
                .0
                .iter()
                .filter(|p| p[3] >= 230)
                .count()
        )
    );
    assert!(
        cut.as_chunks::<4>()
            .0
            .iter()
            .filter(|p| (20..230).contains(&p[3]))
            .count()
            > 30
    );
}

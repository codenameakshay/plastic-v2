#[path = "../../../parity/contracts/support.rs"]
mod support;

use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;
use support::{Fixture, ffprobe, parse_json, passed, png_pixels, run};

fn portrait(f: &Fixture, name: &str) -> PathBuf {
    let file = f.path(name);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::copy(
        support::repo().join("crates/plastic-render/tests/fixtures/source-matte-person.png"),
        &file,
    )
    .unwrap();
    file
}

fn video(f: &Fixture) -> PathBuf {
    let still = portrait(f, "inputs/frame.png");
    let file = f.path("inputs/take.01.mp4");
    passed(run(
        Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-loop", "1", "-framerate", "8", "-i"])
            .arg(still)
            .args(["-t", "0.5", "-an", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-threads", "1"])
            .arg(&file),
        None,
    ));
    file
}

fn path(report: &Value) -> PathBuf {
    PathBuf::from(report["out"].as_str().unwrap())
}

fn mp4_mask(file: &Path, frames: u32) {
    assert_eq!(file.extension().unwrap(), "mp4");
    let probe = ffprobe(file);
    assert!(probe["format"]["format_name"].as_str().unwrap().split(',').any(|name| name == "mp4"));
    let streams = probe["streams"].as_array().unwrap();
    assert_eq!(streams.len(), 1, "the mask must be silent");
    assert_eq!(streams[0]["codec_name"], "h264");
    assert_eq!(streams[0]["r_frame_rate"], "8/1");
    assert_eq!(streams[0]["nb_frames"], frames.to_string());
}

#[test]
fn cutout_uses_the_working_directory_and_replaces_delivery_without_force() {
    let f = Fixture::new();
    let source = portrait(&f, "inputs/portrait.01.png");
    let original = fs::read(&source).unwrap();
    let external = f.json(&["media", "cutout", "$project", "inputs/portrait.01.png"]);
    let default = f.path("portrait.01-cutout.png");
    assert_eq!(path(&external), default);
    let alpha = fs::read(&default).unwrap();
    let (w, h, pixels) = png_pixels(&alpha);
    assert_eq!((w, h), (320, 180));
    assert_eq!(pixels.len(), 320 * 180 * 4);
    assert!(pixels[(90 * 320 + 55) * 4 + 3] <= 5);
    assert!(pixels[(95 * 320 + 150) * 4 + 3] >= 240);
    assert!(!source.with_file_name("portrait.01-cutout.png").exists());

    f.json(&["media", "add", "$project", "inputs/portrait.01.png", "--copy", "--id", "hero"]);
    let attached = f.json(&["media", "cutout", "$project", "hero"]);
    assert_eq!(path(&attached), default, "use the media name, not its ID");
    fs::write(&default, b"old delivery").unwrap();
    let hit = f.json(&["media", "cutout", "$project", "hero"]);
    assert_eq!(hit["cached"], true);
    assert_eq!(fs::read(&default).unwrap(), alpha);
    assert_eq!(fs::read(&source).unwrap(), original);

    fs::rename(&default, f.path("previous-cutout.png")).unwrap();
    fs::hard_link(&source, &default).unwrap();
    let denied = f.output(&["media", "cutout", "$project", "inputs/portrait.01.png"], None);
    assert!(!denied.status.success());
    assert!(String::from_utf8_lossy(&denied.stderr).contains("must not replace its source"));
    assert_eq!(fs::metadata(&default).unwrap().ino(), fs::metadata(&source).unwrap().ino());
    assert_eq!(fs::read(&source).unwrap(), original);

    let [movies, library] = plastic_core::format_ids::LIBRARY_DIR;
    let protected = f.path("home").join(movies).join(library).join("example.bundle");
    fs::create_dir_all(&protected).unwrap();
    let existing = protected.join("portrait.01-cutout.png");
    fs::write(&existing, b"original library data").unwrap();
    let denied = run(
        f.command().current_dir(&protected).args([
            "media", "cutout", f.project.to_str().unwrap(), source.to_str().unwrap(),
        ]),
        None,
    );
    assert!(!denied.status.success());
    assert!(String::from_utf8_lossy(&denied.stderr).contains("must not write inside the reference editor's project library"));
    assert_eq!(fs::read(&existing).unwrap(), b"original library data");
}

#[test]
fn matte_deliveries_refuse_protected_locations_and_output_aliases() {
    let f = Fixture::new();
    let source = portrait(&f, "inputs/portrait.png");
    let original = fs::read(&source).unwrap();
    let assert_denied = |cmd, cwd: &Path, out: &Path, reason| {
        let output = run(f.command().current_dir(cwd).args([
            "media", cmd, f.project.to_str().unwrap(), source.to_str().unwrap(),
            "--out", out.to_str().unwrap(),
        ]), None);
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success() && error.contains(reason), "{out:?}: {error}");
    };

    let library = f.path("library");
    let alias = f.path("aliased-library");
    symlink(&library, &alias).unwrap();
    let protected = library.join("portrait-matte.png");
    fs::write(&protected, b"library sentinel").unwrap();
    assert_denied("matte", &f.dir.0, &alias.join("portrait-matte.png"), "Plastic library");
    let output = run(f.command().current_dir(&library).args([
        "media", "matte", f.project.to_str().unwrap(), source.to_str().unwrap(),
    ]), None);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("Plastic library"));
    assert_eq!(fs::read(protected).unwrap(), b"library sentinel");

    let home = f.path("home");
    let bundle = f.path("bundle-volume");
    fs::create_dir_all(home.join("Movies")).unwrap();
    fs::create_dir(&bundle).unwrap();
    let [movies, library] = plastic_core::format_ids::LIBRARY_DIR;
    symlink(&bundle, home.join(movies).join(library)).unwrap();
    assert_denied("cutout", &f.dir.0, &bundle.join("test.png"), "project library");
    assert!(!bundle.join("test.png").exists());

    let sentinel = f.path("untouched.png");
    fs::write(&sentinel, b"unrelated file").unwrap();
    let out = f.path("portrait-cutout.png");
    symlink(&sentinel, &out).unwrap();
    let output = f.output(&["media", "cutout", "$project", "inputs/portrait.png"], None);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("not be a symlink"));
    assert_eq!(fs::read_link(&out).unwrap(), sentinel);
    assert_eq!(fs::read(&sentinel).unwrap(), b"unrelated file");
    let dangling = f.path("dangling.png");
    symlink(f.path("missing.png"), &dangling).unwrap();
    assert_denied("matte", &f.dir.0, &dangling, "not be a symlink");
    assert!(!f.path("missing.png").exists());

    let source_link = f.path("input-link.png");
    symlink(&source, &source_link).unwrap();
    assert_denied("matte", &f.dir.0, &source_link, "not be a symlink");
    assert_denied("cutout", &f.dir.0, Path::new("./inputs/portrait.png"), "must not replace its source");
    let case_alias = Path::new("inputs/PORTRAIT.png");
    if f.dir.0.join(case_alias).is_file() {
        assert_denied("matte", &f.dir.0, case_alias, "must not replace its source");
    }
    assert_eq!(fs::read(source).unwrap(), original);
}

#[test]
fn default_matte_names_are_safe_filename_components() {
    let f = Fixture::new();
    portrait(&f, "inputs/-lead..name\\next.png");
    let result = f.json(&["media", "cutout", "$project", "inputs/-lead..name\\next.png"]);
    assert_eq!(path(&result), f.path("lead_name_next-cutout.png"));

    portrait(&f, "inputs/-speaker..png");
    f.json(&["media", "add", "$project", "inputs/-speaker..png", "--copy", "--id", "speaker"]);
    let result = f.json(&["media", "cutout", "$project", "speaker"]);
    assert_eq!(path(&result), f.path("speaker-cutout.png"));
}

#[test]
fn failed_encoding_preserves_the_previous_default_delivery() {
    let f = Fixture::new();
    video(&f);
    let delivery = f.path("take.01-matte.mp4");
    fs::write(&delivery, b"previous complete delivery").unwrap();
    let encoder = f.path("bin/ffmpeg");
    f.write("bin/ffmpeg", r#"#!/bin/sh
set -eu
for last do :; done
case "$last" in
    */take.01-matte.mp4|*/mask.mp4)
        printf 'partial encoder output' > "$last"
        printf 'injected encoder failure after writing\n' >&2
        exit 42
        ;;
esac
PATH=${PATH#*:}
export PATH
exec ffmpeg "$@"
"#);
    fs::set_permissions(encoder, fs::Permissions::from_mode(0o700)).unwrap();
    let search = std::env::join_paths(std::iter::once(f.path("bin"))
        .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap()))).unwrap();
    let output = run(f.command().env("PATH", search).args([
        "media", "matte", f.project.to_str().unwrap(), "inputs/take.01.mp4",
    ]), None);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("injected encoder failure after writing"));
    assert_eq!(fs::read(delivery).unwrap(), b"previous complete delivery");
}

#[test]
fn matte_defaults_deliver_external_files_and_reuse_project_cache_files() {
    let f = Fixture::new();
    let still = portrait(&f, "inputs/speaker.png");
    let clip = video(&f);
    let matte = |media, extra: &[&str]| {
        let mut args = vec!["media", "matte", "$project", media];
        args.extend_from_slice(extra);
        f.json(&args)
    };
    let default_png = f.path("speaker-matte.png");
    let default_mp4 = f.path("take.01-matte.mp4");
    for dest in [&default_png, &default_mp4] {
        fs::write(dest, b"old delivery").unwrap();
    }
    let external_png = matte("inputs/speaker.png", &[]);
    let external_mp4 = matte("inputs/take.01.mp4", &[]);
    assert_eq!(path(&external_png), default_png);
    assert_eq!(path(&external_mp4), default_mp4);
    mp4_mask(&default_mp4, 4);
    let external_mask = fs::read(&default_png).unwrap();
    let (w, h, pixels) = png_pixels(&external_mask);
    assert_eq!((w, h, pixels.len()), (320, 180, 320 * 180));
    assert!(pixels[95 * 320 + 150] >= 240 && pixels[90 * 320 + 55] <= 5);
    assert!(!still.with_file_name("speaker-matte.png").exists());
    assert!(!clip.with_file_name("take.01-matte.mp4").exists());

    for (name, id) in [("inputs/speaker.png", "speaker"), ("inputs/take.01.mp4", "take")] {
        f.json(&["media", "add", "$project", name, "--copy", "--id", id]);
    }
    let png = matte("speaker", &[]);
    let mp4 = matte("take", &[]);
    let selected = matte("take", &["--from", "0.125", "--to", "0.375"]);
    assert_eq!(selected["first"], 0.125);
    assert_ne!(path(&mp4), path(&selected));
    mp4_mask(&path(&selected), 3);
    for (media, first) in [("speaker", png), ("take", mp4)] {
        assert_eq!(first["cached"], false);
        let file = path(&first);
        assert!(file.starts_with(f.project.join(".plastic")), "{file:?}");
        assert!(fs::metadata(&file).unwrap().permissions().readonly());
        assert!(fs::OpenOptions::new().write(true).open(&file).is_err());
        let inode = fs::metadata(&file).unwrap().ino();
        let old = fs::read(&file).unwrap();
        let again = matte(media, &[]);
        assert_eq!(again["cached"], true);
        assert_eq!(path(&again), file);
        assert_eq!(fs::metadata(&file).unwrap().ino(), inode, "a cache hit must not replace the file");
        assert_eq!(fs::read(&file).unwrap(), old);
        if media == "take" {
            mp4_mask(&file, 4);
        } else {
            assert_eq!(old, external_mask);
        }
        let forced = matte(media, &["--force"]);
        assert_eq!(forced["cached"], false);
        assert_eq!(path(&forced), file);
        assert_ne!(fs::metadata(&file).unwrap().ino(), inode, "force must publish a new file");
        let denied = run(f.command().env("PLASTIC_LIBRARY", f.path("unused-library")).args([
            "media", "matte", f.project.to_str().unwrap(), media, "--out", file.to_str().unwrap(),
        ]), None);
        assert!(!denied.status.success());
        assert!(String::from_utf8_lossy(&denied.stderr).contains("must not replace a cache file"));

        // The project owner can bypass chmod. A later request must not reuse modified bytes.
        fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
        fs::write(&file, b"modified mask").unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o444)).unwrap();
        let repaired = matte(media, &[]);
        assert_eq!(repaired["cached"], false);
        assert_eq!(path(&repaired), file);
        if media == "take" {
            mp4_mask(&file, 4);
        } else {
            assert_eq!(fs::read(file).unwrap(), external_mask);
        }
    }
}

#[test]
fn mcp_retains_the_mp4_without_writing_to_the_working_directory() {
    let f = Fixture::new();
    video(&f);
    f.json(&["media", "add", "$project", "inputs/take.01.mp4", "--copy", "--id", "take"]);
    let before = f.source();
    let request = json!({
        "jsonrpc":"2.0", "id":1, "method":"tools/call", "params":{
            "name":"matte_media", "arguments":{"project":f.project,"media":"take"}
        }
    });
    let output = passed(run(
        f.command().arg("mcp").env("PLASTIC_MCP_TIMEOUT_SECS", "420"),
        Some(&format!("{request}\n")),
    ));
    let reply = parse_json(&output);
    let result = &reply["result"];
    assert_eq!(result["isError"], false, "{reply}");
    let report = parse_json(result["content"][0]["text"].as_str().unwrap());
    let file = path(&report);
    assert_eq!(file.file_name().unwrap(), "matte.mp4");
    assert!(file.starts_with(&f.dir.0));
    mp4_mask(&file, 4);
    assert!(!f.path("take.01-matte.mp4").exists());
    assert_eq!(f.source(), before);
}

#[test]
fn matte_and_cutout_take_a_bare_file_and_write_into_the_given_project() {
    let f = Fixture::new();
    let source = portrait(&f, "inputs/plate.png");
    // No project argument: the first argument is the file.
    let cut = f.json(&["media", "cutout", source.to_str().unwrap(), "--out", f.path("bare-cut.png").to_str().unwrap()]);
    assert_eq!(path(&cut), f.path("bare-cut.png"));
    assert!(png_pixels(&fs::read(f.path("bare-cut.png")).unwrap()).2.len() == 320 * 180 * 4);
    let matte = f.json(&["media", "matte", source.to_str().unwrap(), "--out", f.path("bare-matte.png").to_str().unwrap()]);
    assert_eq!(path(&matte), f.path("bare-matte.png"));
    // A bare name that is not a file still needs MEDIA.
    assert!(!f.output(&["media", "matte", "$project"], None).status.success());
    // The project folder given to the command may hold its own deliveries.
    let inside = f.project.join("build/plate-cut.png");
    let cut = f.json(&["media", "cutout", "$project", source.to_str().unwrap(), "--out", inside.to_str().unwrap()]);
    assert_eq!(path(&cut), inside);
    assert!(inside.is_file());
}

#[test]
fn mcp_matte_creates_own_project_subdirs_and_rejects_library_root_as_project() {
    let f = Fixture::new();
    let source = portrait(&f, "inputs/plate.png");
    let inside = f.project.join("build/plate-cut.png");
    let request = json!({
        "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {
            "name": "matte_media",
            "arguments": {
                "project": f.project,
                "media": source,
                "cutout": true,
                "out": inside,
            }
        }
    });
    let output = passed(run(
        f.command().arg("mcp").env("PLASTIC_MCP_TIMEOUT_SECS", "420"),
        Some(&format!("{request}\n")),
    ));
    let reply = parse_json(&output);
    let result = &reply["result"];
    assert_eq!(result["isError"], false, "{reply}");
    let report = parse_json(result["content"][0]["text"].as_str().unwrap());
    assert_eq!(path(&report), inside);
    assert!(inside.is_file());
    assert_eq!(png_pixels(&fs::read(&inside).unwrap()).2.len(), 320 * 180 * 4);

    let other = f.path("library/other.plastic");
    fs::create_dir_all(&other).unwrap();
    fs::write(other.join("project.json"), b"{}").unwrap();
    let blocked_dir = other.join("build");
    let blocked_out = blocked_dir.join("plate-cut.png");
    let denied = json!({
        "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {
            "name": "matte_media",
            "arguments": {
                "project": f.path("library"),
                "media": source,
                "cutout": true,
                "out": blocked_out,
            }
        }
    });
    let output = passed(run(
        f.command().arg("mcp").env("PLASTIC_MCP_TIMEOUT_SECS", "420"),
        Some(&format!("{denied}\n")),
    ));
    let reply = parse_json(&output);
    let result = &reply["result"];
    assert_eq!(result["isError"], true, "{reply}");
    assert!(!blocked_dir.exists(), "rejected MCP matte_media must not create directories in another project");
}

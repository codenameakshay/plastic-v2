#[path = "../../../parity/contracts/support.rs"]
mod support;
#[path = "support/c1_cli_preview.rs"]
mod preview;

use plastic_core::model::Project;
use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use support::{Fixture, passed, run};

#[test]
fn rejects_video_cutout_before_creating_a_matte() {
    let f = Fixture::new();
    let out = f.output(
        &[
            "media",
            "cutout",
            "$project",
            "source",
            "--out",
            "cutout.png",
        ],
        None,
    );
    assert!(!out.status.success(), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("requires a still image"),
        "{out:?}"
    );
    assert!(!f.path("cutout.png").exists());
    assert!(!f.project.join(".plastic/matte-media").exists());
}

#[test]
fn lists_transcript_language_pending_and_silent_media() {
    let f = Fixture::new();
    passed(run(
        std::process::Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-f", "lavfi", "-i", "sine=d=0.5"])
            .arg(f.path("voice.wav")),
        None,
    ));
    f.json(&["media", "add", "$project", "voice.wav", "still.png"]);
    let status = |id: &str| {
        let list = f.json(&["media", "ls", "$project"]);
        list["media"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == id)
            .unwrap()["transcript"]
            .clone()
    };
    assert_eq!(status("voice"), json!({"state":"missing","language":null}));
    assert_eq!(
        status("still"),
        json!({"state":"not_applicable","language":null})
    );

    f.write("bin/whisper-cli", r#"#!/bin/bash
set -euo pipefail
while [ "$1" != -of ]; do shift; done
printf '%s' '{"result":{"language":"es"},"transcription":[{"text":"hola","offsets":{"from":10,"to":100}}]}' > "$2.json"
"#);
    fs::set_permissions(f.path("bin/whisper-cli"), fs::Permissions::from_mode(0o755)).unwrap();
    let tool_path = std::env::join_paths(std::iter::once(f.path("bin")).chain(
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()),
    ))
    .unwrap();
    passed(run(
        f.command()
            .env("PATH", tool_path)
            .args(["--json", "audio", "transcribe"])
            .arg(&f.project)
            .args(["voice", "--format", "words"]),
        None,
    ));
    assert_eq!(status("voice"), json!({"state":"ready","language":"es"}));
    let owned = path(&media(&f, "voice")["path"]);
    fs::write(owned, b"the source changed").unwrap();
    assert_eq!(status("voice"), json!({"state":"missing","language":null}));
}

#[test]
fn relinking_media_hides_derivatives_from_the_old_source() {
    let f = Fixture::new();
    f.json(&["media", "add", "$project", "still.png", "--id", "image"]);
    let poster = path(&media(&f, "image")["derivatives"]["poster"]);
    assert!(poster.is_file());
    passed(run(
        std::process::Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-f", "lavfi", "-i", "color=red:s=32x32", "-frames:v", "1", "-threads", "1"])
            .arg(f.path("replacement.png")),
        None,
    ));
    f.json(&["media", "relink", "$project", "image", "replacement.png"]);
    let row = media(&f, "image");
    assert_eq!(path(&row["path"]), f.path("replacement.png"));
    assert!(row["derivatives"]["poster"].is_null(), "{row}");
    assert!(poster.is_file(), "relink must not remove another user's bytes");
}

#[test]
fn lists_media_even_when_its_transcript_sidecar_is_corrupt() {
    let f = Fixture::new();
    video(&f, "speaking.mp4", "red", "320x180");
    f.json(&["media", "add", "$project", "speaking.mp4", "still.png"]);
    let sidecar = f.project.join("transcript.json");
    fs::write(&sidecar, b"invalid JSON").unwrap();
    let speaking = media(&f, "speaking");
    assert_eq!(speaking["exists"], true);
    assert_eq!(speaking["transcript"]["state"], "unavailable");
    assert_eq!(speaking["transcript"]["language"], Value::Null);
    assert_eq!(media(&f, "still")["transcript"]["state"], "not_applicable");
    assert_eq!(fs::read(sidecar).unwrap(), b"invalid JSON");
}

fn media(f: &Fixture, id: &str) -> Value {
    let list = f.json(&["media", "ls", "$project"]);
    list["media"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == id)
        .unwrap()
        .clone()
}

fn path(val: &Value) -> PathBuf {
    PathBuf::from(val.as_str().unwrap())
}

#[test]
fn copies_temporary_and_library_inputs_even_with_no_copy() {
    let f = Fixture::new();
    fs::create_dir(f.path("scratch")).unwrap();
    fs::create_dir(f.path("scratch/plastic-downloads")).unwrap();
    fs::create_dir(f.path("home/Downloads")).unwrap();
    for (input, id) in [
        ("scratch/temp.png", "temp"),
        ("scratch/plastic-downloads/downloaded.png", "downloaded"),
        ("library/library.png", "library"),
    ] {
        let file = f.path(input);
        let expected = fs::read(f.path("still.png")).unwrap();
        fs::write(&file, &expected).unwrap();
        let out = passed(run(
            f.command()
                .env("TMPDIR", f.path("scratch"))
                .args(["--json", "media", "add"])
                .arg(&f.project)
                .arg(&file)
                .arg("--no-copy"),
            None,
        ));
        assert_eq!(support::parse_json(&out)["storage"], "bundle");
        let owned = path(&media(&f, id)["path"]);
        assert!(owned.starts_with(f.project.join("media")));
        assert_eq!(fs::read(&file).unwrap(), expected);
        fs::remove_file(file).unwrap();
        assert_eq!(fs::read(owned).unwrap(), expected);
        assert_eq!(media(&f, id)["exists"], true);
    }
    let downloads = f.path("home/Downloads/external.png");
    fs::copy(f.path("still.png"), &downloads).unwrap();
    let out = passed(run(
        f.command()
            .env("TMPDIR", f.path("scratch"))
            .args(["--json", "media", "add", "--no-copy"])
            .arg(&f.project)
            .arg(&downloads),
        None,
    ));
    assert_eq!(support::parse_json(&out)["storage"], "bundle");
    let copy = path(&media(&f, "external")["path"]);
    let expected = fs::read(&downloads).unwrap();
    assert!(copy.starts_with(f.project.join("media")));
    fs::remove_file(downloads).unwrap();
    assert_eq!(fs::read(copy).unwrap(), expected);
}

#[test]
fn copied_media_uses_a_fresh_name_and_rolls_back_a_failed_add() {
    let f = Fixture::new();
    let folder = f.project.join("media");
    fs::create_dir_all(&folder).unwrap();
    let original = folder.join("still.png");
    fs::write(&original, b"existing asset").unwrap();
    let source = f.path("still.png");
    let bytes = fs::read(&source).unwrap();
    f.json(&["media", "add", "$project", "still.png", "--copy", "--id", "added"]);
    assert_eq!(path(&media(&f, "added")["path"]), folder.join("still-2.png"));
    assert_eq!(fs::read(folder.join("still-2.png")).unwrap(), bytes);
    let before = fs::read(f.project.join("project.json")).unwrap();
    let failed = f.output(&["media", "add", "$project", "still.png", "--copy", "--id", "added"], None);
    assert!(!failed.status.success());
    assert_eq!(fs::read(f.project.join("project.json")).unwrap(), before);
    assert_eq!(fs::read(original).unwrap(), b"existing asset");
    assert_eq!(fs::read(source).unwrap(), bytes);
    assert_eq!(fs::read_dir(folder).unwrap().count(), 2);
}

#[cfg(target_os = "macos")]
fn clone_id(path: &Path) -> u64 {
    use std::ffi::{CString, c_char, c_int, c_ulong, c_void};
    use std::os::unix::ffi::OsStrExt;
    #[repr(C)]
    struct AttrList {
        bitmapcount: u16,
        reserved: u16,
        attributes: [u32; 5],
    }
    unsafe extern "C" {
        fn getattrlist(
            path: *const c_char,
            attrs: *mut AttrList,
            buf: *mut c_void,
            size: usize,
            flags: c_ulong,
        ) -> c_int;
    }
    let name = CString::new(path.as_os_str().as_bytes()).unwrap();
    let mut attrs = AttrList {
        bitmapcount: 5,
        reserved: 0,
        attributes: [0, 0, 0, 0, 0x100],
    };
    let mut buf = [0u8; 12];
    // ATTR_CMNEXT_CLONEID, FSOPT_ATTR_CMN_EXTENDED. The kernel returns a
    // packed u32 length followed by the u64 clone ID.
    let result = unsafe {
        getattrlist(
            name.as_ptr(),
            &mut attrs,
            buf.as_mut_ptr().cast(),
            buf.len(),
            0x20,
        )
    };
    assert_eq!(result, 0, "{path:?}: {}", std::io::Error::last_os_error());
    assert_eq!(u32::from_ne_bytes(buf[..4].try_into().unwrap()), 12);
    u64::from_ne_bytes(buf[4..].try_into().unwrap())
}

#[cfg(target_os = "macos")]
#[test]
fn apfs_owned_copy_shares_clone_identity_not_inode() {
    use std::os::unix::fs::MetadataExt;
    let f = Fixture::new();
    let original = f.path("clip.mp4");
    let bytes = fs::read(&original).unwrap();
    fs::write(f.path("control.mp4"), &bytes).unwrap();
    assert_eq!(
        f.json(&[
            "media", "add", "$project", "clip.mp4", "--copy", "--id", "owned"
        ])["storage"],
        "bundle"
    );
    let copy = path(&media(&f, "owned")["path"]);
    assert_ne!(
        fs::metadata(&original).unwrap().ino(),
        fs::metadata(&copy).unwrap().ino()
    );
    let shared = clone_id(&copy);
    assert_ne!(shared, 0);
    assert_eq!(shared, clone_id(&original));
    assert_ne!(shared, clone_id(&f.path("control.mp4")));
    fs::write(&original, b"replacement").unwrap();
    assert_eq!(fs::read(copy).unwrap(), bytes);
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "mounts a private 16 MiB disk image to check real filesystem errors"]
fn cross_volume_copy_preserves_bytes_and_disk_full_leaves_no_partial_media() {
    use std::os::unix::fs::MetadataExt;
    use std::process::Command;

    struct Mounted(PathBuf);
    impl Drop for Mounted {
        fn drop(&mut self) {
            let result = Command::new("/usr/bin/hdiutil").arg("detach").arg(&self.0).output();
            if !result.as_ref().is_ok_and(|out| out.status.success()) {
                eprintln!("failed to detach test volume {:?}: {result:?}", self.0);
            }
        }
    }

    let f = Fixture::new();
    let image = f.path("test.dmg");
    let mount = f.path("mount");
    fs::create_dir(&mount).unwrap();
    passed(run(Command::new("/usr/bin/hdiutil").args([
        "create", "-size", "16m", "-fs", "HFS+", "-volname", "Plastic review fixture",
    ]).arg(&image), None));
    passed(run(Command::new("/usr/bin/hdiutil").args([
        "attach", "-nobrowse", "-noautoopen", "-noautofsck", "-noverify",
        "-owners", "off", "-mountpoint",
    ]).arg(&mount).arg(&image), None));
    let _guard = Mounted(mount.clone());
    assert_ne!(fs::metadata(&mount).unwrap().dev(), fs::metadata(&f.project).unwrap().dev());

    let original = mount.join("incoming.png");
    let expected = fs::read(f.path("still.png")).unwrap();
    fs::write(&original, &expected).unwrap();
    f.json(&["media", "add", "$project", original.to_str().unwrap(), "--copy"]);
    let copied = path(&media(&f, "incoming")["path"]);
    assert!(copied.starts_with(f.project.join("media")));
    assert_eq!(fs::read(&copied).unwrap(), expected);
    fs::remove_file(original).unwrap();
    assert_eq!(fs::read(copied).unwrap(), expected);

    let constrained = mount.join("small.plastic");
    let project = constrained.to_str().unwrap();
    f.json(&["project", "create", "Small", "--out", project]);
    let media_dir = constrained.join("media");
    fs::create_dir_all(&media_dir).unwrap();
    fs::write(media_dir.join("large.png"), b"keep").unwrap();
    let input = f.path("large.png");
    fs::copy(f.path("still.png"), &input).unwrap();
    fs::File::options().write(true).open(&input).unwrap().set_len(32 * 1024 * 1024).unwrap();
    let before = fs::read(constrained.join("project.json")).unwrap();
    let failed = f.output(&["media", "add", project, input.to_str().unwrap(), "--copy"], None);
    assert!(!failed.status.success());
    assert!(String::from_utf8_lossy(&failed.stderr).contains("No space left on device"), "{failed:?}");
    assert_eq!(fs::read(constrained.join("project.json")).unwrap(), before);
    assert_eq!(fs::read_dir(&media_dir).unwrap().count(), 1);
    assert_eq!(fs::read(media_dir.join("large.png")).unwrap(), b"keep");
    assert_eq!(input.metadata().unwrap().len(), 32 * 1024 * 1024);

    passed(run(f.command().env("TMPDIR", f.path("home"))
        .args(["media", "add"]).arg(&f.project).arg(&input), None));
    let archive = mount.join("full.plasticproj");
    let failed = f.output(&["project", "save-as", "$project", archive.to_str().unwrap()], None);
    assert!(!failed.status.success());
    assert!(String::from_utf8_lossy(&failed.stderr).contains("No space left on device"), "{failed:?}");
    assert!(!archive.exists());
    assert!(!fs::read_dir(&mount).unwrap().any(|entry| {
        entry.unwrap().file_name().as_encoded_bytes().starts_with(b"plastic-cli-")
    }));
}

fn video(f: &Fixture, name: &str, color: &str, size: &str) {
    passed(run(
        std::process::Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-f", "lavfi", "-i"])
            .arg(format!("color={color}:s={size}:r=24:d=0.5"))
            .args([
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=400:duration=0.5",
                "-threads",
                "1",
                "-c:v",
                "libx264",
                "-c:a",
                "aac",
            ])
            .arg(f.path(name)),
        None,
    ));
}

#[test]
fn media_add_resolution_changes_only_the_proxy_and_makes_derivatives() {
    let f = Fixture::new();
    video(&f, "camera.mp4", "red", "1280x800");
    let original = fs::read(f.path("camera.mp4")).unwrap();
    let row = f.json(&["media", "add", "$project", "camera.mp4", "--res", "720p"]);
    assert_eq!(row["proxy_status"]["state"], "ready", "{row}");
    assert_eq!(row["proxy_status"]["resolution"], 720);
    let listed = media(&f, "camera");
    let copy = path(&listed["path"]);
    assert_eq!(fs::read(&copy).unwrap(), original);
    assert_eq!(fs::read(f.path("camera.mp4")).unwrap(), original);
    let orig = f.json(&["media", "probe", "$project", "camera"]);
    assert_eq!(orig["video"]["height"], 800);
    let proxy = support::ffprobe(&path(&row["proxy_status"]["path"]));
    let stream = &proxy["streams"][0];
    assert_eq!(
        (&stream["codec_name"], &stream["width"], &stream["height"]),
        (&json!("prores"), &json!(1280), &json!(800))
    );
    assert_eq!(
        proxy["streams"].as_array().unwrap().len(),
        1,
        "proxy does not replace source audio"
    );
    for (key, dimensions) in [("poster", (320, 200)), ("waveform", (320, 64))] {
        let artifact = path(&listed["derivatives"][key]);
        let decoder = png::Decoder::new(std::io::BufReader::new(fs::File::open(artifact).unwrap()));
        let mut reader = decoder.read_info().unwrap();
        let mut buffer = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut buffer).unwrap();
        assert_eq!((info.width, info.height), dimensions);
        assert!(
            buffer[..info.buffer_size()]
                .windows(2)
                .any(|w| w[0] != w[1]),
            "{key} was flat"
        );
    }

    passed(run(
        std::process::Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-i"])
            .arg(f.path("camera.mp4"))
            .args(["-c:v", "mpeg4", "-c:a", "copy", "-threads", "1"])
            .arg(f.path("legacy.mp4")),
        None,
    ));
    let legacy = f.json(&["media", "add", "$project", "legacy.mp4"]);
    assert_eq!(legacy["proxy_status"]["state"], "ready", "{legacy}");
    assert_eq!(legacy["proxy_status"]["resolution"], 1080);
    let listed = media(&f, "legacy");
    assert!(path(&listed["derivatives"]["poster"]).is_file());
    assert!(path(&listed["derivatives"]["waveform"]).is_file());
    assert_eq!(
        f.json(&["media", "probe", "$project", "legacy"])["video"]["codec"],
        "mpeg4"
    );
    let large = f.json(&["media", "add", "$project", "legacy.mp4", "--id", "large", "--res", "1080p"]);
    assert_eq!(large["proxy_status"]["resolution"], 1080);
    assert_eq!(support::ffprobe(&path(&large["proxy_status"]["path"]))["streams"][0]["height"], 800);
    assert_eq!(fs::read(path(&media(&f, "large")["path"])).unwrap(), fs::read(f.path("legacy.mp4")).unwrap());
    video(&f, "small.mp4", "blue", "320x180");
    f.json(&["media", "add", "$project", "small.mp4", "--res", "720p"]);
    assert_eq!(media(&f, "small")["proxy_status"]["state"], "none");
    assert!(!f.output(&["media", "add", "$project", "small.mp4", "--id", "bad", "--res", "1440p"], None).status.success());
    assert!(f.json(&["media", "ls", "$project"])["media"].as_array().unwrap().iter().all(|row| row["id"] != "bad"));
}

#[test]
fn identical_imports_share_previews_until_the_last_record_is_removed() {
    let f = Fixture::new();
    video(&f, "camera.mp4", "blue", "320x180");
    fs::copy(f.path("camera.mp4"), f.path("second.mp4")).unwrap();
    video(&f, "different.mp4", "red", "320x180");
    f.json(&["media", "add", "$project", "camera.mp4"]);
    let original = media(&f, "camera");
    let poster = path(&original["derivatives"]["poster"]);
    let waveform = path(&original["derivatives"]["waveform"]);
    let stamp = |file: &Path| {
        use std::os::unix::fs::MetadataExt;
        let meta = fs::metadata(file).unwrap();
        (meta.ino(), meta.mtime(), meta.mtime_nsec())
    };
    let before = (stamp(&poster), stamp(&waveform));
    f.json(&["media", "add", "$project", "second.mp4"]);
    assert_eq!(media(&f, "second")["derivatives"], original["derivatives"]);
    assert_eq!((stamp(&poster), stamp(&waveform)), before);
    assert_eq!(f.json(&["media", "rm", "$project", "camera"])["deleted_files"], json!([]));
    assert!(poster.is_file() && waveform.is_file());
    f.json(&["media", "relink", "$project", "second", "different.mp4"]);
    assert_eq!(media(&f, "second")["derivatives"], json!({"poster":null,"waveform":null}));
    let removed = f.json(&["media", "rm", "$project", "second"]);
    assert_eq!(removed["deleted_files"], json!([poster, waveform]));
    assert_eq!(removed["cleanup_errors"], json!([]));
    assert!(!poster.exists() && !waveform.exists());
    assert!(f.path("camera.mp4").is_file() && f.path("second.mp4").is_file() && f.path("different.mp4").is_file());
}

#[test]
fn derivative_failures_do_not_skip_a_saved_import_or_other_artifacts() {
    let f = Fixture::new();
    video(&f, "camera.mp4", "blue", "1280x800");
    let bytes = fs::read(f.path("camera.mp4")).unwrap();
    let ffmpeg = std::env::split_paths(&std::env::var_os("PATH").unwrap())
        .map(|dir| dir.join("ffmpeg")).find(|path| path.is_file()).unwrap();
    f.write("bin/ffmpeg", r#"#!/bin/bash
set -euo pipefail
for arg in "$@"; do
    case "$arg" in
        -frames:v|prores_videotoolbox|prores_ks) printf 'fixture encoder failure\n' >&2; exit 1 ;;
    esac
done
exec "$FIXTURE_FFMPEG" "$@"
"#);
    fs::set_permissions(f.path("bin/ffmpeg"), fs::Permissions::from_mode(0o755)).unwrap();
    let tool_path = std::env::join_paths(std::iter::once(f.path("bin")).chain(
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()),
    )).unwrap();
    let output = passed(run(f.command().env("PATH", tool_path).env("FIXTURE_FFMPEG", ffmpeg)
        .args(["--json", "media", "add"]).arg(&f.project)
        .args(["camera.mp4", "still.png", "--res", "720p"]), None));
    let result = support::parse_json(&output);
    assert_eq!(result["ok"], true);
    assert_eq!(result["skipped"], json!([]));
    assert_eq!(result["added"].as_array().unwrap().len(), 2);
    let added = &result["added"][0];
    assert_eq!(added["proxy_status"]["state"], "unavailable");
    assert!(added["derivative_error"].as_str().unwrap().contains("fixture encoder failure"));
    let listed = media(&f, "camera");
    assert_eq!(listed["derivatives"]["poster"], Value::Null);
    assert!(path(&listed["derivatives"]["waveform"]).is_file());
    assert_eq!(fs::read(path(&listed["path"])).unwrap(), bytes);
    assert_eq!(fs::read(f.path("camera.mp4")).unwrap(), bytes);
}

#[test]
fn removal_keeps_unowned_and_shared_bytes_and_cleans_import_caches() {
    let f = Fixture::new();
    video(&f, "original.mp4", "blue", "1280x800");
    let bytes = fs::read(f.path("original.mp4")).unwrap();
    let row = f.json(&[
        "media",
        "add",
        "$project",
        "original.mp4",
        "--copy",
        "--id",
        "owned",
        "--res",
        "720p",
    ]);
    let proxy = path(&row["proxy_status"]["path"]);
    let owned = media(&f, "owned");
    let copied = path(&owned["path"]);
    let poster = path(&owned["derivatives"]["poster"]);
    let waveform = path(&owned["derivatives"]["waveform"]);
    assert!(proxy.is_file() && poster.is_file() && waveform.is_file());
    let unrelated = f.project.join("media/unmanaged.mp4");
    fs::write(&unrelated, &bytes).unwrap();
    let symlink = f.project.join("media/linked.mp4");
    std::os::unix::fs::symlink(f.path("original.mp4"), &symlink).unwrap();
    f.json(&[
        "media",
        "add",
        "$project",
        unrelated.to_str().unwrap(),
        "--id",
        "unmanaged",
    ]);
    f.json(&[
        "media",
        "add",
        "$project",
        copied.to_str().unwrap(),
        "--id",
        "retained",
    ]);
    f.json(&[
        "media",
        "add",
        "$project",
        "original.mp4",
        "--id",
        "external",
    ]);
    f.json(&[
        "media",
        "relink",
        "$project",
        "external",
        symlink.to_str().unwrap(),
    ]);
    let failed = f.output(&["media", "rm", "$project", "owned", "source"], None);
    assert!(
        !failed.status.success(),
        "cannot remove the source in the timeline"
    );
    assert!(copied.is_file() && proxy.is_file() && poster.is_file());
    let first = f.json(&["media", "rm", "$project", "owned", "unmanaged", "external"]);
    assert_eq!(first["deleted_files"], json!([]));
    assert_eq!(first["cleanup_errors"], json!([]));
    assert!(proxy.is_file() && poster.is_file() && waveform.is_file());
    assert!(
        copied.is_file(),
        "another media ID still uses the owned source"
    );
    assert!(symlink.is_symlink());
    assert_eq!(fs::read(unrelated).unwrap(), bytes);
    assert_eq!(fs::read(f.path("original.mp4")).unwrap(), bytes);
    let last = f.json(&["media", "rm", "$project", "retained"]);
    assert_eq!(last["deleted_files"], json!([poster, waveform]));
    assert_eq!(last["cleanup_errors"], json!([]));
    assert!(!poster.exists() && !waveform.exists());
    assert_eq!(fs::read(&copied).unwrap(), bytes);

    f.json(&[
        "media",
        "add",
        "$project",
        "original.mp4",
        "--copy",
        "--id",
        "replace",
    ]);
    let replacement = path(&media(&f, "replace")["path"]);
    let replaced_poster = path(&media(&f, "replace")["derivatives"]["poster"]);
    fs::write(&replaced_poster, b"foreign preview replacement").unwrap();
    fs::remove_file(&replacement).unwrap();
    fs::write(&replacement, b"foreign replacement").unwrap();
    f.json(&["media", "rm", "$project", "replace"]);
    assert_eq!(fs::read(replacement).unwrap(), b"foreign replacement");
    assert_eq!(fs::read(replaced_poster).unwrap(), b"foreign preview replacement");
}

#[test]
fn removal_keeps_the_only_path_used_by_another_project_and_by_undo() {
    let f = Fixture::new();
    f.json(&["media", "add", "$project", "clip.mp4", "--copy", "--id", "local"]);
    let listed = media(&f, "local");
    let owned = path(&listed["path"]);
    let expected = fs::read(&owned).unwrap();
    f.json(&["new", owned.to_str().unwrap(), "--out", "other.plastic"]);
    let removed = f.json(&["media", "rm", "$project", "local"]);
    assert_eq!(removed["removed"], "local");
    assert_eq!(removed["deleted_files"], json!([listed["derivatives"]["poster"], listed["derivatives"]["waveform"]]));
    let other = f.json(&["media", "ls", "./other.plastic"]);
    assert_eq!(other["media"][0]["exists"], true);
    assert_eq!(path(&other["media"][0]["path"]), owned);
    assert_eq!(fs::read(&owned).unwrap(), expected);
    f.json(&["undo", "$project"]);
    assert_eq!(path(&media(&f, "local")["path"]), owned);
    assert_eq!(fs::read(owned).unwrap(), expected);
}

#[test]
fn removal_keeps_paths_with_traversal_symlinked_folders_case_aliases_and_hard_links() {
    use plastic_core::model::Project;
    let f = Fixture::new();
    f.json(&["media", "add", "$project", "still.png", "--copy", "--id", "owned"]);
    let listed = media(&f, "owned");
    let owned = path(&listed["path"]);
    let bytes = fs::read(&owned).unwrap();
    let external = f.path("outside");
    fs::create_dir(&external).unwrap();
    fs::write(external.join("unowned.png"), &bytes).unwrap();
    std::os::unix::fs::symlink(&external, f.project.join("linked")).unwrap();
    let alias = f.project.join("media/STILL.PNG");
    let hard = f.path("hard.png");
    fs::hard_link(&owned, &hard).unwrap();
    let mut p = Project::load(&f.project).unwrap();
    for (id, path) in [
        ("traversal", PathBuf::from("../../outside/unowned.png")),
        ("symlink", PathBuf::from("linked/unowned.png")),
        ("hard", hard.clone()),
    ] {
        let mut record = p.media["owned"].clone();
        record.path = path;
        p.media.insert(id.to_owned(), record);
    }
    if alias.is_file() {
        let mut record = p.media["owned"].clone();
        record.path = "media/STILL.PNG".into();
        p.media.insert("case".into(), record);
    }
    p.save(&f.project).unwrap();
    let removed = f.json(&["media", "rm", "$project", "owned", "traversal", "symlink", "hard"]);
    assert_eq!(removed["deleted_files"], json!([listed["derivatives"]["poster"]]));
    if p.media.contains_key("case") {
        assert_eq!(media(&f, "case")["exists"], true);
        assert_eq!(fs::read(alias).unwrap(), bytes);
    }
    assert_eq!(fs::read(owned).unwrap(), bytes);
    assert_eq!(fs::read(hard).unwrap(), bytes);
    assert_eq!(fs::read(external.join("unowned.png")).unwrap(), bytes);
    assert!(f.project.join("linked").is_symlink());

    let mut p = Project::load(&f.project).unwrap();
    let mut record = p.media["source"].clone();
    record.path = "media/unowned.png".into();
    p.media.insert("via-media-folder".into(), record);
    p.save(&f.project).unwrap();
    fs::rename(f.project.join("media"), f.project.join("saved-media")).unwrap();
    std::os::unix::fs::symlink(&external, f.project.join("media")).unwrap();
    assert_eq!(f.json(&["media", "rm", "$project", "via-media-folder"])["deleted_files"], json!([]));
    assert_eq!(fs::read(external.join("unowned.png")).unwrap(), bytes);
    assert!(f.project.join("media").is_symlink());

    f.json(&["media", "relink", "$project", "source", "clip.mp4"]);
    let mut p = Project::load(&f.project).unwrap();
    p.media.insert("blocked".into(), p.media["source"].clone());
    p.save(&f.project).unwrap();
    let archive = f.path("foreign-history");
    fs::rename(f.project.join(".revs"), &archive).unwrap();
    std::os::unix::fs::symlink(&archive, f.project.join(".revs")).unwrap();
    let snapshots = || {
        fs::read_dir(&archive).unwrap().map(|entry| {
            let path = entry.unwrap().path();
            (path.clone(), fs::read(path).unwrap())
        }).collect::<std::collections::BTreeMap<_, _>>()
    };
    let before = snapshots();
    let manifest = fs::read(f.project.join("project.json")).unwrap();
    let failed = f.output(&["media", "rm", "$project", "blocked"], None);
    assert!(!failed.status.success());
    assert!(String::from_utf8_lossy(&failed.stderr).contains("history directory"));
    let failed = f.output(&["media", "add", "$project", "still.png", "--copy"], None);
    assert!(!failed.status.success());
    assert!(String::from_utf8_lossy(&failed.stderr).contains("history directory"));
    assert_eq!(snapshots(), before);
    assert_eq!(fs::read(f.project.join("project.json")).unwrap(), manifest);
}

#[test]
fn project_save_as_one_file_keeps_media_and_omits_regenerable_bytes() {
    let f = Fixture::new();
    let expected = fs::read(f.path("clip.mp4")).unwrap();
    let original = fs::read(f.project.join("project.json")).unwrap();
    for dir in ["proxies", "cache", ".revs", ".plastic"] {
        fs::create_dir_all(f.project.join(dir)).unwrap();
        fs::write(f.project.join(dir).join("regenerate.bin"), b"do not ship").unwrap();
    }
    fs::write(f.project.join("keep.txt"), b"project asset").unwrap();
    let report = f.json(&["project", "save-as", "$project", "portable.plasticproj"]);
    assert_eq!(report["copied"], 1);
    assert_eq!(report["missing"], json!([]));
    let archive = f.path("portable.plasticproj");
    assert!(archive.is_file());
    assert_eq!(&fs::read(&archive).unwrap()[..4], b"PK\x03\x04");
    let extracted = f.path("extracted.plastic");
    fs::create_dir(&extracted).unwrap();
    passed(run(
        std::process::Command::new("tar")
            .arg("-xf")
            .arg(&archive)
            .arg("-C")
            .arg(&extracted),
        None,
    ));
    for dir in ["proxies", "cache", ".plastic", ".project.lock"] {
        assert!(
            !extracted.join(dir).exists(),
            "{dir} escaped into the archive"
        );
    }
    assert!(!extracted.join(".revs/regenerate.bin").exists());
    let history = f.json(&["history", "$project"]);
    assert!(!history["revisions"].as_array().unwrap().is_empty());
    assert_eq!(f.json(&["history", extracted.to_str().unwrap()]), history);
    assert_eq!(
        fs::read(extracted.join("keep.txt")).unwrap(),
        b"project asset"
    );
    assert_eq!(fs::read(f.project.join("project.json")).unwrap(), original);
    fs::remove_file(f.path("clip.mp4")).unwrap();
    let manifest: Value =
        serde_json::from_slice(&fs::read(extracted.join("project.json")).unwrap()).unwrap();
    let stored = path(&manifest["project"]["media"]["source"]["path"]);
    assert!(stored.starts_with("media"));
    let listed = f.json(&["media", "ls", extracted.to_str().unwrap()]);
    let new_path = path(&listed["media"][0]["path"]);
    assert_eq!(new_path, extracted.join(stored));
    assert_eq!(fs::read(new_path).unwrap(), expected);
    assert_eq!(listed["media"][0]["exists"], true);
    let previous = fs::read(&archive).unwrap();
    let failed = f.output(
        &["project", "save-as", "$project", "portable.plasticproj"],
        None,
    );
    assert!(!failed.status.success());
    assert_eq!(fs::read(&archive).unwrap(), previous);

    // An absent file can be relinked later, but a path that cannot be resolved
    // must fail the package rather than silently dropping its source.
    let looped = f.path("loop.mp4");
    std::os::unix::fs::symlink("loop.mp4", &looped).unwrap();
    let mut project = plastic_core::model::Project::load(&f.project).unwrap();
    project.media.get_mut("source").unwrap().path = looped;
    project.save(&f.project).unwrap();
    let failed = f.output(&["project", "save-as", "$project", "loop.plasticproj"], None);
    assert!(!failed.status.success());
    assert!(String::from_utf8_lossy(&failed.stderr).contains("resolve media"));
    assert!(!f.path("loop.plasticproj").exists());
}

#[test]
fn project_open_routes_an_outside_copy_and_an_archive_to_the_library() {
    fn bundle_files(root: &Path) -> std::collections::BTreeMap<PathBuf, Vec<u8>> {
        fn walk(root: &Path, dir: &Path, files: &mut std::collections::BTreeMap<PathBuf, Vec<u8>>) {
            for entry in fs::read_dir(dir).unwrap() {
                let entry = entry.unwrap();
                let file = entry.path();
                if entry.file_type().unwrap().is_dir() {
                    walk(root, &file, files);
                } else {
                    files.insert(file.strip_prefix(root).unwrap().to_owned(), fs::read(file).unwrap());
                }
            }
        }
        let mut files = std::collections::BTreeMap::new();
        walk(root, root, &mut files);
        files
    }

    let f = Fixture::new();
    let source = f.path("outside.plastic");
    f.json(&["new", "clip.mp4", "--out", "./outside.plastic"]);
    f.json(&["project", "rename", "./outside.plastic", "Original"]);
    let transcript = br#"[{"text":"hello","start":0.1,"end":0.2,"media":"source","src":[0.1,0.2]}]"#;
    fs::write(source.join("transcript.json"), transcript).unwrap();
    let timeline = Project::load(&source).unwrap().tracks;
    assert!(timeline.iter().any(|track| !track.items.is_empty()));
    let before = fs::read(source.join("project.json")).unwrap();
    let footage = fs::read(f.path("clip.mp4")).unwrap();
    let source_id = f.json(&["project", "show", "./outside.plastic"])["id"].clone();
    f.json(&[
        "project",
        "save-as",
        "./outside.plastic",
        "portable.plasticproj",
    ]);
    let archive = f.path("portable.plasticproj");
    let archived = fs::read(&archive).unwrap();
    // Opening a copy must not even create a lock in a freshly received bundle.
    fs::remove_file(source.join(".project.lock")).unwrap();
    let source_files = bundle_files(&source);

    preview::stub_preview(&f);
    for (arg, name, missing) in [
        ("./outside.plastic", "outside", false),
        ("./portable.plasticproj", "portable", false),
        ("./missing.plasticproj", "missing", true),
    ] {
        if name != "outside" && f.path("clip.mp4").exists() {
            fs::rename(f.path("clip.mp4"), f.path("unavailable.mp4")).unwrap();
        }
        if missing {
            let saved = f.json(&["project", "save-as", "./outside.plastic", arg]);
            assert_eq!(saved["missing"], json!(["source"]));
            assert_eq!(saved["unresolved_after_reopen"], json!(["source"]));
        }
        let original_archive = (name != "outside").then(|| fs::read(f.path(arg)).unwrap());
        // Import ahead of an existing name collision, without touching it.
        let occupied = f.path(&format!("library/{name}.plastic"));
        fs::create_dir(&occupied).unwrap();
        fs::write(occupied.join("sentinel"), b"existing destination").unwrap();
        let result = passed(run(
            preview::stub_cli(&f).args(["--json", "project", "open", arg]),
            None,
        ));
        let imported = f.path(&format!("library/{name}-2.plastic"));
        let report = support::parse_json(&result);
        assert_eq!(report["project"], json!(imported));
        assert_eq!(
            fs::read_to_string(imported.join("launch-args")).unwrap(),
            format!("{}\n--no-activate\n", imported.display())
        );
        fs::write(imported.join("stub-stop"), "").unwrap();
        let show = f.json(&["project", "show", imported.to_str().unwrap()]);
        assert_ne!(show["id"], source_id);
        assert_eq!(show["name"], "Original");
        assert_eq!(Project::load(&imported).unwrap().tracks, timeline);
        assert_eq!(fs::read(imported.join("transcript.json")).unwrap(), transcript);
        let list = f.json(&["media", "ls", imported.to_str().unwrap()]);
        assert_eq!(list["media"][0]["exists"], !missing);
        let copy = path(&list["media"][0]["path"]);
        assert!(copy.starts_with(&imported));
        if !missing {
            assert_eq!(fs::read(&copy).unwrap(), footage);
            fs::write(copy, b"changed copy").unwrap();
        } else {
            let result = f.output(&["--json", "verify", imported.to_str().unwrap()], None);
            assert_eq!(result.status.code(), Some(1));
            let checked = support::parse_json(&String::from_utf8(result.stdout).unwrap());
            assert!(checked["problems"].as_array().unwrap().iter().any(|problem| {
                problem.as_str().is_some_and(|message| message.contains("media source file is missing"))
            }));
        }
        f.json(&["project", "rename", imported.to_str().unwrap(), "Changed copy"]);
        assert_eq!(bundle_files(&occupied).len(), 1);
        assert_eq!(fs::read(occupied.join("sentinel")).unwrap(), b"existing destination");
        if let Some(bytes) = original_archive {
            assert_eq!(fs::read(f.path(arg)).unwrap(), bytes);
        }
    }
    assert_eq!(fs::read(source.join("project.json")).unwrap(), before);
    assert_eq!(bundle_files(&source), source_files);
    assert_eq!(fs::read(f.path("unavailable.mp4")).unwrap(), footage);
    assert_eq!(fs::read(archive).unwrap(), archived);
    assert!(!source.join("launch-args").exists());

    let nested = source.join("new/library");
    let failed = run(
        preview::stub_cli(&f)
            .env("PLASTIC_LIBRARY", &nested)
            .args(["--json", "project", "open", "./outside.plastic"]),
        None,
    );
    assert!(!failed.status.success());
    assert!(!source.join("new").exists(), "failed open wrote inside the original");

    let journal = source.join(".project-transaction.json");
    let pending = serde_json::to_vec(&json!({
        "project_before": before, "sidecar_before": null, "history_revision": null
    })).unwrap();
    fs::write(&journal, &pending).unwrap();
    let failed = run(
        preview::stub_cli(&f)
            .args(["--json", "project", "open", "./outside.plastic"]),
        None,
    );
    assert!(!failed.status.success());
    assert_eq!(fs::read(&journal).unwrap(), pending);
    assert_eq!(fs::read(source.join("project.json")).unwrap(), before);
    let failed = f.output(&[
        "project", "save-as", "./outside.plastic", "pending.plasticproj",
    ], None);
    assert!(!failed.status.success());
    assert!(!f.path("pending.plasticproj").exists());
    assert_eq!(fs::read(journal).unwrap(), pending);
    assert_eq!(fs::read(source.join("project.json")).unwrap(), before);
}

#[test]
fn media_matte_writes_a_timed_h264_mask_and_a_grayscale_png() {
    let f = Fixture::new();
    let portrait =
        support::repo().join("crates/plastic-render/tests/fixtures/source-matte-person.png");
    fs::copy(portrait, f.path("portrait.png")).unwrap();
    passed(run(
        std::process::Command::new("ffmpeg")
            .args([
                "-nostdin",
                "-v",
                "error",
                "-loop",
                "1",
                "-framerate",
                "24",
                "-i",
            ])
            .arg(f.path("portrait.png"))
            .args([
                "-t", "0.5", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-threads", "1",
            ])
            .arg(f.path("portrait.mp4")),
        None,
    ));
    let args = [
        "media",
        "matte",
        "$project",
        "portrait.mp4",
        "--from",
        "0.125",
        "--to",
        "0.25",
        "--fast",
        "--occlusion",
    ];
    let report = f.json(&args);
    assert_eq!(report["first"], 0.125);
    assert_eq!(report["frames"], 4);
    assert_eq!(report["cached"], false);
    assert_eq!(report["subjectShare"], 1.0);
    let output = path(&report["out"]);
    assert_eq!(output, f.path("portrait-matte.mp4"));
    let info = support::ffprobe(&output);
    let stream = &info["streams"][0];
    assert_eq!(stream["codec_name"], "h264");
    assert_eq!(stream["nb_frames"], "4");
    assert_eq!(stream["r_frame_rate"], "24/1");
    assert_eq!(info["streams"].as_array().unwrap().len(), 1);
    let decoded = run(
        std::process::Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-i"])
            .arg(&output)
            .args(["-f", "rawvideo", "-pix_fmt", "gray", "-threads", "1", "-"]),
        None,
    );
    assert!(decoded.status.success(), "{decoded:?}");
    let (frames, tail) = decoded.stdout.as_chunks::<{ 320 * 180 }>();
    assert_eq!(frames.len(), 4);
    assert!(tail.is_empty());
    for frame in frames {
        assert_eq!(frame[95 * 320 + 150], 255);
        assert_eq!(frame[90 * 320 + 10], 0);
    }
    assert_eq!(f.json(&args)["cached"], true);
    let png = f.json(&[
        "media",
        "matte",
        "$project",
        "portrait.png",
        "--fast",
        "--occlusion",
        "--out",
        "still-matte.png",
    ]);
    assert_eq!(png["first"], 0.0);
    assert_eq!(png["frames"], 1);
    let decoded = run(
        std::process::Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-i"])
            .arg(f.path("still-matte.png"))
            .args(["-f", "rawvideo", "-pix_fmt", "rgb24", "-threads", "1", "-"]),
        None,
    );
    assert!(decoded.status.success(), "{decoded:?}");
    assert_eq!(decoded.stdout.len(), 320 * 180 * 3);
    let (pixels, tail) = decoded.stdout.as_chunks::<3>();
    assert!(tail.is_empty());
    assert!(pixels.iter().all(|p| p[0] == p[1] && p[1] == p[2]));
    assert!(decoded.stdout[(95 * 320 + 150) * 3] >= 250);
    assert!(decoded.stdout[(90 * 320 + 10) * 3] <= 5);
}

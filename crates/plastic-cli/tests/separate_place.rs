use serde_json::json;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(0);

fn scratch() -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "plastic-separate-cli-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn stamp() -> String {
    let bytes = include_str!("../../../tools/separate/separate.py")
        .bytes()
        .chain(include_str!("../../../tools/separate/requirements.txt").bytes());
    let hash = bytes.fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
    });
    format!("{hash:016x}")
}

#[test]
fn separate_place_runs_cli_with_cached_fake_sidecar_and_preserves_clip_state() {
    let root = scratch();
    let home = root.join("home");
    let project = root.join("edit.plastic");
    let media = project.join("media");
    let separation = home.join("Library/Application Support/plastic/separation");
    std::fs::create_dir_all(&media).unwrap();
    std::fs::create_dir_all(separation.join("venv/bin")).unwrap();

    let audio = media.join("voice.wav");
    let existing = media.join("voice-dialogue.wav");
    std::fs::write(&existing, b"untracked dialogue").unwrap();
    let generated = Command::new("ffmpeg")
        .args([
            "-nostdin",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=48000:duration=2",
            "-y",
        ])
        .arg(&audio)
        .status()
        .unwrap();
    assert!(generated.success());

    let model = json!({
        "id": "fixture", "name": "fixture",
        "canvas": {"width": 2, "height": 2, "fps": 60, "sample_rate": 48000},
        "media": {"voice": {"name": "voice.wav", "path": "media/voice.wav", "type": "audio", "duration": 1411200000}},
        "tracks": [{
            "id": "voice-track", "name": "Voice", "kind": "audio", "visible": false,
            "muted": true, "locked": true, "solo": true,
            "items": [{"id": "voice-clip", "name": "voice", "type": "audio", "media": "voice",
                "src_in": 352800000, "start": 1411200000, "end": 2116800000,
                "gain": {"volume": 73}, "speed": {"rate": 1.5, "reverse": false, "source_end": null},
                "hidden": true}]
        }]
    });
    std::fs::write(
        project.join("project.json"),
        serde_json::to_vec(&json!({
            "format": "plastic-project", "version": 1, "project": model
        }))
        .unwrap(),
    )
    .unwrap();

    let fake_python = separation.join("venv/bin/python");
    std::fs::write(&fake_python, r##"#!/bin/sh
out="$5"
mkdir -p "$out"
ffmpeg -nostdin -v error -f lavfi -i sine=frequency=330:sample_rate=48000:duration=2 -y "$out/dialogue.wav"
ffmpeg -nostdin -v error -f lavfi -i sine=frequency=220:sample_rate=48000:duration=2 -y "$out/music.wav"
printf '{"dialogue":"%s/dialogue.wav","music":"%s/music.wav","cleaned":null}\n' "$out" "$out"
"##).unwrap();
    std::fs::set_permissions(&fake_python, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::write(separation.join("ready"), stamp()).unwrap();

    let result = Command::new(env!("CARGO_BIN_EXE_plastic"))
        .env("HOME", home)
        .args([
            "audio",
            "separate",
            project.to_str().unwrap(),
            "voice",
            "--place",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(std::fs::read(&existing).unwrap() == b"untracked dialogue", "separation overwrote an existing file");
    let saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(project.join("project.json")).unwrap()).unwrap();
    let tracks = saved["project"]["tracks"].as_array().unwrap();
    assert_eq!(saved["project"]["media"]["voice-dialogue-2"]["path"], "media/voice-dialogue-2.wav");
    let clip = tracks
        .iter()
        .flat_map(|t| t["items"].as_array().unwrap())
        .find(|i| i["id"] == "voice-clip")
        .unwrap();
    assert!(clip["hidden"].as_bool().unwrap());
    assert_eq!(clip["gain"]["volume"], 0);
    let stem_tracks: Vec<_> = tracks
        .iter()
        .filter(|t| t["name"] == "Dialogue" || t["name"] == "Music")
        .collect();
    assert_eq!(stem_tracks.len(), 2);
    for track in stem_tracks {
        assert_eq!(track["visible"].as_bool(), Some(false));
        assert_eq!(track["muted"].as_bool(), Some(true));
        assert_eq!(track["locked"].as_bool(), Some(true));
        assert_eq!(track["solo"].as_bool(), Some(true));
        let stem = &track["items"][0];
        assert_eq!(
            (stem["start"].as_i64(), stem["end"].as_i64()),
            (Some(1411200000), Some(2116800000))
        );
        assert!(stem["hidden"].as_bool().unwrap());
        assert_eq!(stem["gain"]["volume"], 73);
        assert_eq!(stem["speed"]["rate"], 1.5);
    }

    let retry = Command::new(env!("CARGO_BIN_EXE_plastic"))
        .env("HOME", root.join("home"))
        .args([
            "audio",
            "separate",
            project.to_str().unwrap(),
            "voice",
            "--place",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(
        retry.status.success(),
        "{}",
        String::from_utf8_lossy(&retry.stderr)
    );
    let retry_result: serde_json::Value = serde_json::from_slice(&retry.stdout).unwrap();
    assert_eq!(
        retry_result["clips_placed"], 0,
        "retry must not place duplicate audible copies"
    );
    let after_retry: serde_json::Value =
        serde_json::from_slice(&std::fs::read(project.join("project.json")).unwrap()).unwrap();
    let items: usize = after_retry["project"]["tracks"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|t| t["name"] == "Dialogue" || t["name"] == "Music")
        .map(|t| t["items"].as_array().unwrap().len())
        .sum();
    assert_eq!(items, 2);
    std::fs::remove_dir_all(root).unwrap();
}

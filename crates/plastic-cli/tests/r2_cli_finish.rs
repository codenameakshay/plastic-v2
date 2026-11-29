#[path = "../../../parity/contracts/support.rs"]
mod support;

use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader},
    path::Path,
    process::{Command, Stdio},
    sync::mpsc,
    time::Duration,
};
use support::{Fixture, ffprobe, parse_json, passed, run};

fn youtube_project(f: &Fixture) {
    let mut edited = f.source();
    edited["project"]["canvas"]["width"] = json!(1920);
    edited["project"]["canvas"]["height"] = json!(1080);
    edited["project"]["canvas"]["fps"] = json!(60);
    f.write("youtube.json", &edited.to_string());
    f.json(&["source", "apply", "$project", "youtube.json"]);
}

#[test]
fn bare_cli_export_warns_on_stderr_and_explicit_60_keeps_the_project_rate() {
    let f = Fixture::new();
    youtube_project(&f);
    let bare = f.output(
        &["--json", "export", "$project", "bare.mp4", "--to", "0.2"],
        None,
    );
    let diagnostics = String::from_utf8_lossy(&bare.stderr);
    let warnings: Vec<_> = diagnostics
        .lines()
        .filter(|line| line.contains("bare CLI export"))
        .collect();
    assert_eq!(warnings.len(), 1, "{diagnostics}");
    assert!(
        warnings[0].contains("project is 60 fps") && warnings[0].contains("--fps 60"),
        "{diagnostics}"
    );
    assert_eq!(parse_json(&passed(bare))["out"], "bare.mp4");
    assert_eq!(
        ffprobe(&f.path("bare.mp4"))["streams"][0]["r_frame_rate"],
        "30/1"
    );
    let explicit = f.output(
        &[
            "--json",
            "export",
            "$project",
            "explicit.mp4",
            "--to",
            "0.2",
            "--fps",
            "60",
        ],
        None,
    );
    assert!(!String::from_utf8_lossy(&explicit.stderr).contains("bare CLI export"));
    passed(explicit);
    let probe = ffprobe(&f.path("explicit.mp4"));
    assert_eq!(probe["streams"][0]["r_frame_rate"], "60/1");
    assert_eq!(probe["streams"][0]["nb_frames"], "12");
}

#[test]
fn mcp_export_without_a_frame_rate_keeps_1080p60() {
    let f = Fixture::new();
    youtube_project(&f);
    let out = f.path("mcp.mp4");
    let request = json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{
        "name":"export_video","arguments":{"project":f.project,"out":out,"to":0.2,"noWait":false}
    }});
    let response = parse_json(&passed(run(
        f.command().arg("mcp"),
        Some(&format!("{request}\n")),
    )));
    assert_eq!(response["result"]["isError"], false, "{response}");
    let probe = ffprobe(&out);
    let video = &probe["streams"][0];
    assert_eq!(video["width"], 1920);
    assert_eq!(video["height"], 1080);
    assert_eq!(video["r_frame_rate"], "60/1");
    assert_eq!(video["nb_frames"], "12");
}

#[test]
fn mcp_uses_a_valid_canvas_rate_outside_the_export_presets() {
    let f = Fixture::new();
    let mut project = plastic_core::model::Project::load(&f.project).unwrap();
    project.canvas.fps = 15;
    project.save(&f.project).unwrap();
    let out = f.path("source-rate.mp4");
    let request = json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{
        "name":"export_video","arguments":{"project":f.project,"out":out,"to":0.2,"noWait":false}
    }});
    let response = parse_json(&passed(run(
        f.command().arg("mcp"),
        Some(&format!("{request}\n")),
    )));
    assert_eq!(response["result"]["isError"], false, "{response}");
    let probe = ffprobe(&out);
    assert_eq!(probe["streams"][0]["r_frame_rate"], "15/1");
    assert_eq!(probe["streams"][0]["nb_frames"], "3");
    let cli = f.output(
        &["export", "$project", "cli-fallback.mp4", "--to", "0.2"],
        None,
    );
    let diagnostic = String::from_utf8_lossy(&cli.stderr);
    assert_eq!(diagnostic.matches("bare CLI export").count(), 1);
    assert!(diagnostic.contains("Use plastic render to keep the project frame rate."));
    passed(cli);
    assert_eq!(
        ffprobe(&f.path("cli-fallback.mp4"))["streams"][0]["r_frame_rate"],
        "30/1"
    );
}

#[test]
fn render_and_detached_jobs_keep_their_requested_rates() {
    let f = Fixture::new();
    youtube_project(&f);
    let render = f.output(
        &["render", "$project", "--out", "render.mp4", "--to", "0.2"],
        None,
    );
    assert!(!String::from_utf8_lossy(&render.stderr).contains("bare CLI export"));
    passed(render);
    assert_eq!(
        ffprobe(&f.path("render.mp4"))["streams"][0]["r_frame_rate"],
        "60/1"
    );
    f.json(&["preview", "$project", "--out", "preview.mp4", "--to", "0.2"]);
    let preview = ffprobe(&f.path("preview.mp4"));
    assert_eq!(preview["streams"][0]["height"], 720);
    assert_eq!(preview["streams"][0]["r_frame_rate"], "30/1");

    let cli = f.output(
        &[
            "--json",
            "export",
            "$project",
            "cli.mp4",
            "--to",
            "0.2",
            "--no-wait",
        ],
        None,
    );
    assert_eq!(
        String::from_utf8_lossy(&cli.stderr)
            .matches("bare CLI export")
            .count(),
        1
    );
    let cli = parse_json(&passed(cli));
    let cases = [
        ("default.mp4", None, "60/1", "12"),
        ("override.mp4", Some(24), "24/1", "5"),
    ];
    let wait = |id: &str| {
        for _ in 0..150 {
            let row = f.json(&["jobs", "status", id]);
            if row["state"] != "running" {
                assert_eq!(row["state"], "done", "{row}");
                let log = fs::read_to_string(row["logPath"].as_str().unwrap()).unwrap();
                assert!(!log.contains("bare CLI export"), "{log}");
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        panic!("export job {id} did not finish");
    };
    wait(cli["jobId"].as_str().unwrap());
    let probe = ffprobe(&f.path("cli.mp4"));
    assert_eq!(probe["streams"][0]["r_frame_rate"], "30/1");
    assert_eq!(probe["streams"][0]["nb_frames"], "6");

    let cli = f.output(
        &[
            "--json",
            "export",
            "$project",
            "deliver.mp4",
            "--to",
            "0.2",
            "--no-wait",
            "--fps",
            "60",
        ],
        None,
    );
    assert!(!String::from_utf8_lossy(&cli.stderr).contains("bare CLI export"));
    wait(parse_json(&passed(cli))["jobId"].as_str().unwrap());
    let probe = ffprobe(&f.path("deliver.mp4"));
    let video = &probe["streams"][0];
    assert_eq!(
        (video["width"].as_u64(), video["height"].as_u64()),
        (Some(1920), Some(1080))
    );
    assert_eq!(video["r_frame_rate"], "60/1");
    assert_eq!(video["nb_frames"], "12");

    for (name, override_rate, fps, frames) in cases {
        let out = f.path(name);
        let mut args = json!({"project":f.project,"out":out,"to":0.2,"noWait":true});
        if let Some(rate) = override_rate {
            args["frameRate"] = json!(rate);
        }
        let request = json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{
            "name":"export_video","arguments":args
        }});
        let response = parse_json(&passed(run(
            f.command().arg("mcp"),
            Some(&format!("{request}\n")),
        )));
        assert_eq!(response["result"]["isError"], false, "{response}");
        let job = &response["result"]["structuredContent"]["job"];
        wait(job["id"].as_str().unwrap_or_else(|| panic!("{response}")));
        let probe = ffprobe(&out);
        let video = &probe["streams"][0];
        assert_eq!(video["r_frame_rate"], fps);
        assert_eq!(video["nb_frames"], frames);
    }
}

#[test]
fn premiere_sequence_rate_reaches_render_and_explicit_delivery() {
    let f = Fixture::new();
    // Premiere timebase: 254016000000 ticks/s divided by 4233600000 ticks/frame.
    let source =
        include_str!("fixtures/premiere-two-sequences.xml").replace("8467200000", "4233600000");
    f.write("sequence.prproj", &source);
    f.json(&[
        "project",
        "import-premiere",
        "sequence.prproj",
        "--sequence",
        "Two",
        "--out",
        "premiere.plastic",
    ]);
    let mut imported = f.json(&["source", "print", "premiere.plastic"]);
    assert_eq!(imported["project"]["canvas"]["fps"], 60);
    let media = f.source();
    imported["project"]["tracks"] = media["project"]["tracks"].clone();
    imported["project"]["media"] = media["project"]["media"].clone();
    imported["project"]["media"]["source"]["path"] = json!(f.path("clip.mp4"));
    f.write("premiere-edit.json", &imported.to_string());
    f.json(&["source", "apply", "premiere.plastic", "premiere-edit.json"]);
    f.json(&[
        "render",
        "premiere.plastic",
        "--out",
        "premiere-render.mp4",
        "--to",
        "0.2",
    ]);
    assert_eq!(
        ffprobe(&f.path("premiere-render.mp4"))["streams"][0]["r_frame_rate"],
        "60/1"
    );
    f.json(&[
        "export",
        "premiere.plastic",
        "premiere-export.mp4",
        "--to",
        "0.2",
        "--fps",
        "60",
    ]);
    let probe = ffprobe(&f.path("premiere-export.mp4"));
    let video = &probe["streams"][0];
    assert_eq!(
        (video["width"].as_u64(), video["height"].as_u64()),
        (Some(1920), Some(1080))
    );
    assert_eq!(video["r_frame_rate"], "60/1");
}

#[test]
fn editor_export_api_keeps_1080p60_with_video_media() {
    use plastic_render::export::{ExportOptions, export};

    let f = Fixture::new();
    youtube_project(&f);
    let project = plastic_core::model::Project::load(&f.project).unwrap();
    let out = f.path("editor.mp4");
    let options = ExportOptions {
        out: out.clone(),
        frames: Some(0..12),
        bitrate_mbps: 4,
        repo_root: support::repo(),
        code_workers: 1,
        cancel: Default::default(),
        codec: Default::default(),
        size: None,
        fps: None,
    };
    assert_eq!(
        export(&project, &f.project, &options, &mut |_, _, _| {})
            .unwrap()
            .frames,
        12
    );
    let probe = ffprobe(&out);
    let video = &probe["streams"][0];
    assert_eq!(video["width"], 1920);
    assert_eq!(video["height"], 1080);
    assert_eq!(video["r_frame_rate"], "60/1");
    assert_eq!(video["nb_frames"], "12");
}

#[test]
fn history_restores_timeline_and_aspect_without_reverting_current_media() {
    let f = Fixture::new();
    let before = f.source();
    let mut edited = before.clone();
    edited["project"]["tracks"][0]["items"][0]["text"] = json!("After the edit");
    edited["project"]["canvas"]["height"] = json!(120);
    edited["project"]["canvas"]["fps"] = json!(60);
    edited["project"]["markers"] = json!([{"id":"edit-marker","at":"0.5s","name":"Review"}]);
    f.write("timeline.json", &edited.to_string());
    f.json(&["source", "apply", "$project", "timeline.json"]);
    let target = f.json(&["history", "$project"])["revisions"][0]["rev"].to_string();
    f.json(&["media", "add", "$project", "still.png", "--id", "new-media"]);
    fs::copy(f.path("clip.mp4"), f.path("relinked.mp4")).unwrap();
    f.json(&["media", "relink", "$project", "source", "relinked.mp4"]);
    let current = f.source();

    f.json(&["undo", "$project", &target]);
    let restored = f.source();
    assert_eq!(restored["project"]["media"], current["project"]["media"]);
    assert_eq!(restored["project"]["tracks"], before["project"]["tracks"]);
    assert_eq!(restored["project"]["markers"], before["project"]["markers"]);
    let mut canvas = before["project"]["canvas"].clone();
    canvas["fps"] = json!(60);
    assert_eq!(restored["project"]["canvas"], canvas);
    assert!(
        restored["project"]["media"]["source"]["path"]
            .as_str()
            .unwrap()
            .ends_with("relinked.mp4")
    );
    assert_eq!(
        f.json(&["history", "$project"])["revisions"][0]["label"],
        "before undo"
    );
    f.json(&["undo", "$project"]);
    assert_eq!(f.source()["project"], current["project"]);
}

#[test]
fn history_will_not_replace_current_source_media_with_an_old_graphic() {
    let f = Fixture::new();
    let plain = plastic_core::model::Project::load(&f.project).unwrap();
    let mut graphic = plain.clone();
    graphic.media.insert(
        "reused".into(),
        plastic_core::model::Media {
            name: "Graphic".into(),
            path: "reused.tsx".into(),
            kind: plastic_core::model::MediaKind::Code {
                source: "export default (_input) => <div />".into(),
                width: 160,
                height: 90,
                assets: Default::default(),
            },
        },
    );
    graphic.tracks[0].items[0].content = plastic_core::model::Content::Code {
        media: "reused".into(),
        src_in: plastic_core::time::Time::ZERO,
        look: Default::default(),
    };
    graphic.save(&f.project).unwrap();
    let mut current = plain;
    let mut current_source = current.media["source"].clone();
    current_source.path = f.path("clip.mp4");
    current.media.insert("reused".into(), current_source);
    let target =
        plastic_core::history::save_with_history(&current, &f.project, "replace graphic ID")
            .unwrap()
            .unwrap();
    let history = f.json(&["history", "$project"]);

    let undo = f.output(&["undo", "$project", &target.to_string()], None);
    assert!(!undo.status.success());
    assert!(
        String::from_utf8_lossy(&undo.stderr)
            .contains("graphic reused conflicts with current media")
    );
    assert_eq!(
        plastic_core::model::Project::load(&f.project).unwrap(),
        current
    );
    assert_eq!(f.json(&["history", "$project"]), history);
}

#[test]
fn every_saved_timeline_regenerates_source_with_the_current_revision() {
    let f = Fixture::new();
    let file = f.project.join("timeline.tsx");
    let before = fs::read_to_string(&file).unwrap();
    assert_eq!(f.tsx(), before);
    assert!(before.contains("Parity title"));
    f.set_title("Saved through another command");
    let after = fs::read_to_string(&file).unwrap();
    assert_ne!(before, after);
    assert!(after.contains("Saved through another command"));
    assert!(
        after
            .lines()
            .any(|line| line.strip_prefix("// plastic:rev ") == f.source()["revision"].as_str())
    );
    assert_eq!(f.tsx(), after);
    assert_eq!(f.json(&["source", "check", "$project"])["ops"], json!([]));
}

#[test]
fn bundle_source_check_recovers_an_interrupted_save_before_reading_source() {
    let f = Fixture::new();
    let project_file = f.project.join("project.json");
    let source_file = f.project.join("timeline.tsx");
    let journal = f.project.join(".project-transaction.json");
    let before_project = fs::read(&project_file).unwrap();
    let before_source = fs::read(&source_file).unwrap();
    let mut staged = plastic_core::model::Project::load(&f.project).unwrap();
    staged.name = "Interrupted save".into();
    staged.save(&f.project).unwrap();
    let staged_revision = f.source()["revision"].as_str().unwrap().to_owned();
    fs::write(
        &journal,
        json!({
            "project_before": before_project, "sidecar_before": null, "history_revision": null,
            "source_changed": true, "source_before": before_source,
        })
        .to_string(),
    )
    .unwrap();
    // Both new files were renamed, but the writer never committed the transaction.
    assert!(
        fs::read_to_string(&source_file)
            .unwrap()
            .contains(&staged_revision)
    );
    let checked = f.json(&["source", "check", "$project"]);
    assert_eq!(checked["ok"], true);
    assert_eq!(checked["ops"], json!([]));
    assert_eq!(fs::read(&project_file).unwrap(), before_project);
    assert_eq!(fs::read(&source_file).unwrap(), before_source);
    assert!(!journal.exists());
}

#[test]
fn a_valid_lut_survives_an_invalid_lut_without_changing_the_timeline() {
    let f = Fixture::new();
    let source_before = f.source();
    let cube = "LUT_3D_SIZE 2\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n";
    f.write("valid.cube", cube);
    f.write("luts.tsx", r#"<timeline aspect="16:9"><track id="graded">
        <clip id="broken" src="source" start={0} end={1} colorGrade={{lut:{file:"./missing.cube"}}}/>
        <clip id="valid" src="source" start={1} end={2} colorGrade={{lut:{file:"./valid.cube"}}}/>
      </track></timeline>"#);

    let checked = f.output(&["source", "check", "$project", "luts.tsx"], None);
    assert!(!checked.status.success());
    assert!(!f.project.join("luts").exists());
    let applied = f.output(&["source", "apply", "$project", "luts.tsx"], None);
    assert!(!applied.status.success());
    assert!(String::from_utf8_lossy(&applied.stderr).contains("missing.cube"));
    assert_eq!(f.source(), source_before);
    let files: Vec<_> = fs::read_dir(f.project.join("luts"))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(fs::read_to_string(files[0].path()).unwrap(), cube);
    let name = files[0].file_name();
    let name = name.to_str().unwrap();
    assert!(
        String::from_utf8_lossy(&applied.stderr)
            .contains(&format!("imported LUT: valid.cube (luts/{name})"))
    );
    let header = fs::read_to_string(f.project.join("timeline.tsx")).unwrap();
    assert!(header.contains(files[0].file_name().to_str().unwrap()));
    assert!(header.contains("missing.cube"));
}

#[test]
fn graphics_require_one_parameter_and_only_allow_mutating_fresh_locals() {
    let f = Fixture::new();
    for (name, source, rule) in [
        (
            "zero.tsx",
            "export default () => <div />",
            "composition-contract",
        ),
        (
            "two.tsx",
            "export default (a, b) => <div />",
            "composition-contract",
        ),
        (
            "rest.tsx",
            "export default (...input) => <div />",
            "composition-contract",
        ),
        (
            "shared.tsx",
            "export default function Graphic(input) { input.width = 64; return <div />; }",
            "persistent-state",
        ),
    ] {
        f.write(name, source);
        let rejected = f.output(&["code", "check", name, "--duration", "0.1"], None);
        assert!(!rejected.status.success(), "{name}");
        let output = [rejected.stdout, rejected.stderr].concat();
        assert!(
            String::from_utf8_lossy(&output).contains(rule),
            "{}",
            String::from_utf8_lossy(&output)
        );
    }
    f.write(
        "fresh.tsx",
        r#"export default function Graphic({ width, height }) {
      const style = { width, height }; style.backgroundColor = 'red';
      return <div style={style} />;
    }"#,
    );
    let allowed = f.json(&["code", "check", "fresh.tsx", "--duration", "0.1"]);
    assert!(!allowed["frames"].as_array().unwrap().is_empty());
}

#[test]
fn proxy_fps_changes_cache_and_clock_without_touching_the_original() {
    let f = Fixture::new();
    let original = fs::read(f.path("clip.mp4")).unwrap();
    let build = |extra: &[&str]| {
        let mut args = vec!["media", "proxy", "$project", "source"];
        args.extend(extra);
        f.json(&args)["media"][0]["proxy_status"]["path"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let twelve = build(&["--fps", "12"]);
    let t = ffprobe(Path::new(&twelve));
    assert_eq!(t["streams"][0]["r_frame_rate"], "12/1");
    assert_eq!(t["streams"][0]["nb_frames"], "36");
    assert_eq!(t["streams"][0]["start_time"], "0.000000");
    assert_eq!(t["streams"][0]["duration"], "3.000000");
    let modified = fs::metadata(&twelve).unwrap().modified().unwrap();
    assert_eq!(build(&["--fps", "12"]), twelve);
    assert_eq!(fs::metadata(&twelve).unwrap().modified().unwrap(), modified);
    let six = build(&["--fps", "6"]);
    assert_ne!(six, twelve);
    assert_eq!(ffprobe(Path::new(&six))["streams"][0]["nb_frames"], "18");
    assert_eq!(build(&[]), six, "direct play should keep the existing proxy");
    let source = build(&["--force"]);
    assert_ne!(source, six);
    assert_eq!(ffprobe(Path::new(&source))["streams"][0]["nb_frames"], "72");
    assert_eq!(fs::read(f.path("clip.mp4")).unwrap(), original);
}

#[test]
fn media_no_wait_flushes_after_poster_and_before_waveform() {
    use std::os::unix::fs::PermissionsExt as _;
    let f = Fixture::new();
    let which = Command::new("/usr/bin/which")
        .arg("ffmpeg")
        .output()
        .unwrap();
    assert!(which.status.success());
    let ffmpeg = String::from_utf8(which.stdout).unwrap();
    f.write(
        "bin/ffmpeg",
        r#"#!/bin/sh
set -eu
case " $* " in
  *" -f f32le pipe:1 "*)
    : > "$R2_WAVE_WAIT"
    i=0
    while [ ! -f "$R2_WAVE_GO" ]; do
      [ "$i" -lt 400 ] || exit 97
      /bin/sleep 0.05
      i=$((i + 1))
    done
    ;;
esac
exec "$R2_REAL_FFMPEG" "$@"
"#,
    );
    fs::set_permissions(f.path("bin/ffmpeg"), fs::Permissions::from_mode(0o755)).unwrap();
    let paths = std::env::join_paths(
        std::iter::once(f.path("bin"))
            .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())),
    )
    .unwrap();
    let mut child = f
        .command()
        .env("PATH", paths)
        .env("R2_REAL_FFMPEG", ffmpeg.trim())
        .env("R2_WAVE_WAIT", f.path("wave.wait"))
        .env("R2_WAVE_GO", f.path("wave.go"))
        .args(
            [
                "--json",
                "media",
                "add",
                "$project",
                "clip.mp4",
                "--id",
                "early",
                "--no-wait",
                "--fps",
                "12",
            ]
            .map(|word| f.expand(word)),
        )
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut reader = BufReader::new(child.stdout.take().unwrap());
    let (send, receive) = mpsc::channel();
    let read = std::thread::spawn(move || {
        let mut line = String::new();
        let _ = send.send(reader.read_line(&mut line).map(|_| line));
    });
    let row = receive.recv_timeout(Duration::from_secs(15));
    let live = child.try_wait().unwrap().is_none();
    let info = f.json(&["media", "list", "$project"]);
    let before = info["media"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == "early")
        .cloned();
    let wait = f.path("wave.wait");
    for _ in 0..100 {
        if wait.exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let reached_waveform = wait.exists();
    f.write("wave.go", "continue");
    let done = child.wait_with_output().unwrap();
    read.join().unwrap();

    let row: Value = serde_json::from_str(&row.unwrap().unwrap()).unwrap();
    assert_eq!(row["media"], "early");
    assert!(
        live && reached_waveform,
        "waveform did not remain in progress"
    );
    let before = before.unwrap();
    assert!(before["derivatives"]["poster"].as_str().is_some());
    assert!(before["derivatives"]["waveform"].is_null());
    passed(done);
    let info = f.json(&["media", "list", "$project"]);
    let after = info["media"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == "early")
        .unwrap();
    assert!(after["derivatives"]["waveform"].as_str().is_some());
    let proxy = after["proxy_status"]["path"]
        .as_str()
        .unwrap_or_else(|| panic!("{after}"));
    assert_eq!(
        ffprobe(Path::new(proxy))["streams"][0]["r_frame_rate"],
        "12/1"
    );
    let removed = f.json(&["media", "rm", "$project", "early"]);
    assert_eq!(removed["removed"], "early");
    assert!(!removed["deleted_files"].as_array().unwrap().contains(&json!(proxy)));
    assert!(Path::new(proxy).is_file());
    assert!(f.path("clip.mp4").is_file());
}

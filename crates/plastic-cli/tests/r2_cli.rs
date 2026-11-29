#[path = "../../../parity/contracts/support.rs"]
mod support;

use serde_json::{Value, json};
use std::{
    fs,
    time::{Duration, Instant},
};
use support::{Fixture, ffprobe, parse_json, passed, run};

#[test]
fn source_defaults_to_bundle_file_for_check_and_apply() {
    let f = Fixture::new();
    let current = f.source();
    let changed = f.tsx().replace(
        "textContent=\"Parity title\"",
        "textContent=\"Bundle edit\"",
    );
    f.write("library/demo.plastic/timeline.tsx", &changed);
    f.write(
        "timeline.tsx",
        "the file in the working directory is not the bundle file",
    );

    let checked = f.json(&["source", "check", "$project"]);
    assert_eq!(checked["ok"], true);
    assert!(!checked["ops"].as_array().unwrap().is_empty());
    assert_eq!(f.source(), current);
    assert_eq!(
        fs::read_to_string(f.project.join("timeline.tsx")).unwrap(),
        changed
    );

    let applied = f.json(&["source", "apply", "$project"]);
    assert_eq!(applied["applied"], true);
    assert_eq!(applied["ops"], checked["ops"]);
    assert_eq!(
        f.source()["project"]["tracks"][0]["items"][0]["text"],
        "Bundle edit"
    );
}

#[test]
fn source_warns_about_a_bad_grade_field_but_saves_valid_values() {
    let f = Fixture::new();
    let before = f.source();
    f.write(
        "grade.tsx",
        r#"<timeline aspect="16:9">
  <track id="graded"><clip id="shot" src="source" start={0} end={3}
    colorGrade={{ saturation: 0.5, wheels: { gain: { g: 0.125 } },
      curves: { red: "not a curve", green: [[0, 0.125], [1, 1]] } }} />
  </track>
</timeline>"#,
    );

    let checked = f.json(&["source", "check", "$project", "grade.tsx"]);
    assert_eq!(checked["ok"], true);
    let warnings = checked["diagnostics"].as_array().unwrap();
    assert_eq!(warnings.len(), 1, "{checked}");
    assert_eq!(warnings[0]["severity"], "warning");
    assert_eq!(warnings[0]["line"], 2);
    assert!(
        warnings[0]["message"]
            .as_str()
            .unwrap()
            .contains("colorGrade.curves.red")
    );
    assert_eq!(f.source(), before);

    let applied = f.json(&["source", "apply", "$project", "grade.tsx"]);
    assert_eq!(applied["applied"], true);
    assert_eq!(applied["diagnostics"], checked["diagnostics"]);
    let source = fs::read_to_string(f.project.join("timeline.tsx")).unwrap();
    assert!(source.contains("warning: malformed colorGrade.curves.red; field ignored (line 2)"), "{source}");
    assert_eq!(f.tsx(), source);
    let saved = f.source();
    let look = &saved["project"]["tracks"][0]["items"][0]["look"];
    assert_eq!(look["grade"]["saturation"], 0.5);
    assert_eq!(look["grade"]["gain"]["g"], 0.125);
    assert_eq!(
        look["color"]["curves"]["green"],
        json!([[0.0, 0.125], [1.0, 1.0]])
    );
    assert_eq!(look["color"]["curves"]["red"], json!([]));
}

#[test]
fn source_print_lists_owned_luts_and_prints_reusable_file_references() {
    let f = Fixture::new();
    f.write(
        "look.cube",
        &format!("LUT_3D_SIZE 2\n{}", "0 0 0\n".repeat(8)),
    );
    f.write(
        "grade.tsx",
        r#"<timeline aspect="16:9">
  <track id="graded"><clip id="shot" src="source" start={0} end={3}
    colorGrade={{ lut: { file: "./look.cube", intensity: 0.5 } }} />
  </track>
</timeline>"#,
    );
    let report = f.json(&["source", "apply", "$project", "grade.tsx"]);
    let lut = report["imported_luts"][0]["path"].as_str().unwrap();
    fs::copy(f.path("look.cube"), f.project.join("luts/unused.cube")).unwrap();
    fs::remove_file(f.path("look.cube")).unwrap();

    let source = f.tsx();
    let (header, timeline) = source.split_once("export default").unwrap();
    assert!(header.contains(&format!("//   \"{lut}\"")), "{header}");
    assert!(header.contains("//   \"luts/unused.cube\""), "{header}");
    assert!(
        timeline.contains(&format!("\"file\":\"{lut}\"")),
        "{timeline}"
    );
    assert!(!timeline.contains("luts/unused.cube"));
    let page = f.json(&[
        "source", "print", "$project", "--from", "1", "--lines", "20",
    ]);
    assert!(page["source"].as_str().unwrap().contains(lut));

    fs::rename(&f.project, f.path("moved.plastic")).unwrap();
    f.write("moved.plastic/timeline.tsx", &source.replace("0.5", "0.75"));
    let reapplied = f.json(&["source", "apply", "moved.plastic"]);
    assert_eq!(reapplied["applied"], true);
    assert_eq!(reapplied["imported_luts"], json!([]));
    let updated = f.json(&["source", "print", "moved.plastic"]);
    assert_eq!(
        updated["project"]["tracks"][0]["items"][0]["look"]["color"]["lut"]["intensity"],
        0.75
    );
}

#[test]
fn export_defaults_to_mp4_aspect_preset_and_30_fps() {
    let f = Fixture::new();
    let mut project = f.source();
    project["project"]["canvas"]["width"] = json!(160);
    project["project"]["canvas"]["height"] = json!(120);
    project["project"]["canvas"]["fps"] = json!(24);
    f.write("aspect.json", &project.to_string());
    f.json(&["source", "apply", "$project", "aspect.json"]);
    let before = f.source();

    f.json(&["export", "$project", "default", "--to", "0.25"]);
    let stream = &ffprobe(&f.path("default.mp4"))["streams"][0];
    assert_eq!(stream["codec_name"], "h264");
    assert_eq!(stream["width"], 1280);
    assert_eq!(stream["height"], 960);
    assert_eq!(stream["r_frame_rate"], "30/1");

    f.json(&[
        "export",
        "$project",
        "override.mp4",
        "--size",
        "160x120",
        "--fps",
        "24",
        "--to",
        "0.25",
    ]);
    let stream = &ffprobe(&f.path("override.mp4"))["streams"][0];
    assert_eq!(stream["width"], 160);
    assert_eq!(stream["height"], 120);
    assert_eq!(stream["r_frame_rate"], "24/1");
    assert_eq!(f.source(), before);
}

fn wait_for_job(f: &Fixture, job: &Value) -> (Value, String) {
    let id = job["jobId"].as_str().unwrap();
    let until = Instant::now() + Duration::from_secs(90);
    let state = loop {
        let state = f.json(&["jobs", "status", id]);
        if state["state"] != "running" {
            break state;
        }
        if Instant::now() > until {
            f.json(&["jobs", "cancel", id]);
            panic!("export job did not finish: {state}");
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let log = fs::read_to_string(job["logPath"].as_str().unwrap()).unwrap();
    (state, log)
}

fn diary_events(log: &str) -> Vec<Value> {
    log.lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect()
}

#[test]
fn background_export_diary_records_encoder_phases_retry_and_outcome() {
    let f = Fixture::new();
    f.json(&[
        "graphic",
        "$project",
        "graphic.tsx",
        "--at",
        "0",
        "--duration",
        "0.2",
    ]);
    let output = run(
        f.command()
            .env("NODE_ENV", "test")
            .env("PLASTIC_TEST_CAPTURE_TIMEOUTS", "1")
            .args(
                [
                    "--json",
                    "export",
                    "$project",
                    "ready.mp4",
                    "--no-wait",
                    "--size",
                    "160x90",
                    "--to",
                    "0.15",
                    "--code-workers",
                    "1",
                ]
                .map(|arg| f.expand(arg)),
            ),
        None,
    );
    let job = parse_json(&passed(output));
    let (state, log) = wait_for_job(&f, &job);
    assert_eq!(state["state"], "done", "{state}\n{log}");
    let probe = ffprobe(&f.path("ready.mp4"));
    let encoder = probe["streams"][0]["tags"]["encoder"].as_str().unwrap();
    let expected_encoder = plastic_media::encode::h264_encoder();
    assert_eq!(encoder.split_whitespace().last(), Some(expected_encoder));
    let events = diary_events(&log);
    assert!(
        events.contains(&json!({"event":"export.encoder", "encoder":expected_encoder})),
        "{log}"
    );
    let phases: Vec<_> = events
        .iter()
        .filter(|event| event["event"] == "export.phase")
        .map(|event| {
            assert!(event["elapsed_ms"].is_u64(), "{event}");
            event["phase"].as_str().unwrap()
        })
        .collect();
    assert_eq!(phases, ["prepare", "code", "audio", "video"], "{log}");
    assert!(log.contains("screenshot retries: 1"), "{log}");
    assert_eq!(events.last().unwrap()["outcome"], "succeeded", "{log}");

    let bad = f.json(&[
        "export",
        "$project",
        "failed.mp4",
        "--no-wait",
        "--from",
        "100",
    ]);
    let (state, log) = wait_for_job(&f, &bad);
    assert_eq!(state["state"], "failed", "{state}\n{log}");
    assert!(!f.path("failed.mp4").exists());
    let events = diary_events(&log);
    let finish = events.last().unwrap();
    assert_eq!(finish["event"], "export.render.finish");
    assert_eq!(finish["outcome"], "failed");
    assert!(finish["error"].as_str().unwrap().contains("range"), "{log}");
}

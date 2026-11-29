#[path = "../../../parity/contracts/support.rs"]
mod support;

use plastic_core::model::{Content, Project};
use plastic_core::time::Time;
use serde_json::{Value, json};
use std::fs;
use std::process::Command;
use std::time::{Duration, Instant};
use support::{Fixture, Scratch, parse_json, passed};

#[test]
fn import_help_describes_suffix_independent_read_only_bundle_input() {
    let output = Command::new(env!("CARGO_BIN_EXE_plastic"))
        .args(["import", "--help"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let help = String::from_utf8(output.stdout).unwrap();
    assert!(help.contains("project directory or bundle"), "{help}");
    assert!(help.contains("project.json"), "{help}");
    assert!(help.contains("timeline.tsx is optional"), "{help}");
    assert!(help.contains("source is read-only"), "{help}");
}

#[test]
fn verify_and_capture_docs_are_the_shipped_markdown() {
    let scratch = Scratch::new();
    for topic in ["verify", "capture"] {
        let output = Command::new(env!("CARGO_BIN_EXE_plastic"))
            .env("HOME", &scratch.0)
            .env("PLASTIC_LIBRARY", scratch.0.join("library"))
            .args(["docs", topic])
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        assert_eq!(
            output.stdout,
            fs::read(support::repo().join(format!("skills/plastic/commands/{topic}.md"))).unwrap(),
            "{topic}"
        );
    }
}

#[test]
fn motion_kit_docs_are_listed_and_printed_unchanged() {
    let scratch = Scratch::new();
    let docs = |args: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_plastic"))
            .env("HOME", &scratch.0)
            .env("PLASTIC_LIBRARY", scratch.0.join("library"))
            .arg("docs")
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        output.stdout
    };
    let index = String::from_utf8(docs(&[])).unwrap();
    let (_, techniques) = index.split_once("\n## Techniques\n").unwrap();
    let (techniques, _) = techniques.split_once("\n## ").unwrap();
    assert!(techniques.lines().any(|line| line == "- motion-kit"));
    assert_eq!(
        docs(&["motion-kit"]),
        fs::read(support::repo().join("skills/plastic/techniques/motion-kit.md")).unwrap()
    );
}

#[test]
fn capture_and_render_use_different_browser_priorities() {
    let scratch = Scratch::new();
    let result = Command::new("node")
        .env("HOME", &scratch.0)
        .env("TMPDIR", &scratch.0)
        .env("PLASTIC_LIBRARY", scratch.0.join("library"))
        .current_dir(support::repo())
        .args(["--test", "--test-reporter=tap", "tools/capture/cli2_core_browser.test.mjs"])
        .output()
        .unwrap();
    assert!(passed(result).contains("# pass 1"));
}

#[test]
fn bundle_lint_reports_detached_items_and_unrendered_graphics_read_only() {
    let scratch = Scratch::new();
    let bundle = scratch.0.join("foreign.bundle");
    fs::create_dir(&bundle).unwrap();
    let original = json!({
        "format":plastic_core::format_ids::BUNDLE_FORMAT, "version":1, "media":[],
        "project":{"id":"foreign","name":"Foreign edit","aspectRatio":"16:9",
            "tracks":[{"id":"video","type":"video","name":"Video","order":0}],
            "timelineItems":[
                {"id":"title","type":"text","trackId":"video","mediaItemId":"used","startTime":0,"endTime":1},
                {"id":"detached","type":"text","trackId":"former-video","startTime":1,"endTime":2},
                {"id":"unassigned","type":"text","trackId":null,"startTime":2,"endTime":3}
            ],
            "media":[
                {"id":"old-title","data":{"type":"text","content":"Unused","fileName":"Old title"}},
                {"id":"old-code","data":{"type":"code","fileName":"Old graphic",
                    "code":{"source":"export default function Graphic() { return null; }","width":160,"height":90}}},
                {"id":"used","data":{"type":"text","content":"Kept","fileName":"Used title"}}
            ]
        }
    });
    let path = bundle.join("project.json");
    fs::write(&path, original.to_string()).unwrap();
    let (id, findings) = plastic_core::bundle::lint_bundle_references(&bundle).unwrap();
    assert_eq!(id, "foreign");
    assert_eq!(findings.len(), 4, "{findings:?}");
    assert_eq!(
        (findings[0].rule, findings[0].severity),
        ("missing-track", "error")
    );
    assert_eq!(findings[0].item.as_deref(), Some("detached"));
    assert!(findings[0].description.contains("former-video"));
    assert_eq!(findings[1].item.as_deref(), Some("unassigned"));
    for (finding, media) in findings[2..].iter().zip(["old-title", "old-code"]) {
        assert_eq!(
            (finding.rule, finding.severity),
            ("orphaned-graphics", "warning")
        );
        assert!(finding.description.contains(media));
    }
    assert!(
        plastic_core::bundle::import_bundle(&bundle)
            .unwrap_err()
            .to_string()
            .contains("former-video")
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), original.to_string());
    assert_eq!(fs::read_dir(&bundle).unwrap().count(), 1);

    let mut fixed = original;
    fixed["project"]["timelineItems"]
        .as_array_mut()
        .unwrap()
        .truncate(1);
    fs::write(&path, fixed.to_string()).unwrap();
    let imported = plastic_core::bundle::import_bundle(&bundle).unwrap();
    assert_eq!(imported.project.item_count(), 1);
    assert!(
        matches!(&imported.project.tracks[0].items[0].content, Content::Text { text, .. } if text == "Kept")
    );
    assert!(!imported.project.media.contains_key("old-title"));
    assert!(imported.project.media.contains_key("old-code"));
    assert_eq!(fs::read_to_string(&path).unwrap(), fixed.to_string());
}

#[test]
fn media_only_saves_preserve_twenty_timeline_revisions_and_tsx_merge_bases() {
    let f = Fixture::new();
    for n in 1..=22 {
        f.json(&[
            "set",
            "$project",
            "title",
            &json!({"text": format!("Edit {n}")}).to_string(),
        ]);
    }
    let before = f.json(&["history", "$project"]);
    let revisions = before["revisions"].as_array().unwrap();
    assert_eq!(revisions.len(), 20);
    assert!(
        revisions
            .windows(2)
            .all(|pair| pair[0]["rev"].as_u64() > pair[1]["rev"].as_u64())
    );
    let oldest = revisions[19]["rev"].as_u64().unwrap().to_string();
    let old_tsx = f.tsx().replace("Edit 22", "Merged after catalog pruning");
    for n in 1..=22 {
        let name = format!("shot-{n}.mp4");
        fs::copy(f.path("clip.mp4"), f.path(&name)).unwrap();
        f.json(&["media", "add", "$project", &name]);
    }
    assert_eq!(f.json(&["history", "$project"]), before);
    let saved = f.source();
    assert_eq!(saved["project"]["media"].as_object().unwrap().len(), 23);
    f.json(&["undo", "$project", &oldest]);
    assert_eq!(
        f.source()["project"]["tracks"][0]["items"][0]["text"],
        "Edit 2"
    );
    assert_eq!(f.source()["project"]["media"], saved["project"]["media"]);

    f.json(&["undo", "$project"]); // Restoring the before-undo snapshot is redo.
    assert_eq!(f.source(), saved);
    f.write("old.tsx", &old_tsx);
    let merged = f.json(&["source", "apply", "$project", "old.tsx"]);
    assert_eq!(merged["applied"], true);
    assert_eq!(
        f.source()["project"]["tracks"][0]["items"][0]["text"],
        "Merged after catalog pruning"
    );
    assert_eq!(f.source()["project"]["media"], saved["project"]["media"]);

    let fresh = f.tsx().replace("Merged after catalog pruning", "Merged across media save");
    assert_ne!(fresh, f.tsx());
    fs::copy(f.path("clip.mp4"), f.path("after-print.mp4")).unwrap();
    f.json(&["media", "add", "$project", "after-print.mp4"]);
    f.write("working.tsx", &fresh);
    let applied = f.json(&["source", "apply", "$project", "working.tsx"]);
    assert_eq!(applied["applied"], true);
    assert_eq!(
        f.source()["project"]["tracks"][0]["items"][0]["text"],
        "Merged across media save"
    );
    assert_eq!(
        f.source()["project"]["media"].as_object().unwrap().len(),
        24
    );
}

#[test]
fn premiere_motion_and_opacity_follow_trimmed_clip_time() {
    let f = Fixture::new();
    let xml = include_str!("fixtures/premiere-linked-edit.xml")
        // Premiere can round a unit-speed picture OutPoint by one sequence frame.
        .replace("<OutPoint>1270080000000</OutPoint>", "<PlaybackSpeed>1</PlaybackSpeed><OutPoint>1261612800000</OutPoint>")
        .replace(
            r#"<Component ObjectRef="11"/><Component ObjectRef="12"/>"#,
            r#"<Component ObjectRef="11"/><Component ObjectRef="12"/><Component ObjectRef="40"/><Component ObjectRef="41"/>"#,
        )
        .replace("</PremiereData>", r#"
<VideoFilterComponent ObjectID="40"><MatchName>AE.ADBE Motion</MatchName><Component><Params><Param ObjectRef="42"/><Param ObjectRef="43"/><Param ObjectRef="44"/></Params></Component></VideoFilterComponent>
<VideoFilterComponent ObjectID="41"><MatchName>AE.ADBE Opacity</MatchName><Component><Params><Param ObjectRef="45"/></Params></Component></VideoFilterComponent>
<VideoComponentParam ObjectID="42"><Name>Position</Name><ParameterID>1</ParameterID><Keyframes>508032000000,0.5:0.5,0;1016064000000,0.75:0.25,0</Keyframes></VideoComponentParam>
<VideoComponentParam ObjectID="43"><Name>Scale</Name><ParameterID>2</ParameterID><Keyframes>508032000000,50,4;1016064000000,150,0</Keyframes></VideoComponentParam>
<VideoComponentParam ObjectID="44"><Name>Rotation</Name><ParameterID>5</ParameterID><Keyframes>508032000000,0,5;1016064000000,32,0</Keyframes></VideoComponentParam>
<VideoComponentParam ObjectID="45"><Name>Opacity</Name><ParameterID>1</ParameterID><Keyframes>254016000000,100,0;1016064000000,40,0</Keyframes></VideoComponentParam>
</PremiereData>"#);
    f.write("animated.prproj", &xml);
    fs::create_dir(f.path("media")).unwrap();
    fs::copy(f.path("clip.mp4"), f.path("media/linked.mov")).unwrap();
    let report = f.json(&[
        "project",
        "import-premiere",
        "animated.prproj",
        "--out",
        "animated.plastic",
    ]);
    let issues = report["issues"].to_string();
    assert!(
        issues.contains("animated Top uses its first value"),
        "{report}"
    );
    for field in ["Position", "Scale", "Rotation", "Opacity"] {
        assert!(!issues.contains(&format!("animated {field}")), "{report}");
    }
    let project = Project::load(&f.path("animated.plastic")).unwrap();
    let item = project
        .tracks
        .iter()
        .flat_map(|track| &track.items)
        .find(|item| item.name == "Picture shot")
        .unwrap();
    let Content::Video { look, src_in, speed, .. } = &item.content else {
        panic!("{item:?}")
    };
    assert_eq!(
        (item.start.secs(), item.end.secs(), src_in.secs()),
        (1.0, 4.0, 2.0)
    );
    assert_eq!((speed.rate, speed.source_end.unwrap().secs()), (1.0, 5.0));
    let audio = project.tracks.iter().flat_map(|track| &track.items)
        .find(|item| item.name == "Audio shot").unwrap();
    let Content::Audio { src_in, speed, .. } = &audio.content else {
        panic!("{audio:?}")
    };
    assert_eq!(
        (audio.start.secs(), audio.end.secs(), src_in.secs(), speed.source_end.unwrap().secs()),
        (0.5, 4.5, 1.5, 5.5)
    );
    let at = |ms| plastic_core::motion::animate(look, Time::from_millis(ms));
    assert!((at(0).opacity - 0.8).abs() < 1e-5);
    let half = at(500);
    assert_eq!((half.x, half.y, half.scale), (120.0, -67.5, 0.5));
    assert!((half.opacity - 0.7).abs() < 1e-5);
    assert!((half.rotation - 4.0).abs() < 1e-5, "{half:?}");
    let end = at(2000);
    assert_eq!(
        (end.x, end.y, end.scale, end.rotation),
        (480.0, -270.0, 1.5, 32.0)
    );
    assert_eq!(end.opacity, 0.4);
}

#[test]
fn rejected_edit_publishes_only_valid_luts_and_inventory_reuses_them() {
    let f = Fixture::new();
    let cube = format!("LUT_3D_SIZE 2\n{}", "0 0 0\n".repeat(8));
    f.write("look.cube", &cube);
    f.write("invalid.cube", "LUT_3D_SIZE 2\n0 0 0\n");
    let source = |path: &str| {
        format!(
            r#"<timeline aspect="16:9"><track id="picture">
        <clip id="target" src="source" start={{0}} end={{1}} colorGrade={{{{lut:{{file:{path:?}}}}}}} />
        </track></timeline>"#
        )
    };
    f.write("edit.tsx", &source("invalid.cube"));
    let invalid = f.output(&["source", "apply", "$project", "edit.tsx"], None);
    assert_eq!(invalid.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("parse LUT"));
    assert!(!f.project.join("luts").exists());

    let authored = source("look.cube");
    f.write("edit.tsx", &authored);
    let planned = f.json(&["source", "check", "$project", "edit.tsx"]);
    let path = planned["would_import_luts"][0]["path"].as_str().unwrap();
    assert!(!f.project.join(path).exists());
    let rejected = authored.replace(
        "</track>",
        r#"<clip id="bad" src="source" start={0} end={0} /></track>"#,
    );
    f.write("edit.tsx", &rejected);
    let before = f.source();
    let history = f.json(&["history", "$project"]);
    let destination = f.project.join(path);
    fs::create_dir(destination.parent().unwrap()).unwrap();
    let existing = cube.replace("0 0 0", "1 1 1");
    fs::write(&destination, &existing).unwrap();
    let collision = f.output(&["source", "apply", "$project", "edit.tsx"], None);
    assert_eq!(collision.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&collision.stderr).contains("already exists with different contents"));
    assert_eq!(fs::read_to_string(&destination).unwrap(), existing);
    assert_eq!(f.source(), before);
    assert_eq!(f.json(&["history", "$project"]), history);
    fs::remove_file(&destination).unwrap();
    let refusal = f.output(&["source", "apply", "$project", "edit.tsx"], None);
    assert_eq!(refusal.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&refusal.stderr)
            .contains(&format!("imported LUT: look.cube ({path})")),
        "{refusal:?}"
    );
    assert_eq!(f.source(), before);
    assert_eq!(f.json(&["history", "$project"]), history);
    assert_eq!(fs::read_to_string(f.project.join(path)).unwrap(), cube);
    let header = f.tsx();
    assert!(
        header.lines().any(|l| l == format!("//   {path:?}")),
        "{header}"
    );
    assert!(!header.contains("id=\"target\""), "{header}");
    f.write("edit.tsx", &source(path));
    let replayed = f.json(&["source", "apply", "$project", "edit.tsx"]);
    assert_eq!(replayed["applied"], true);
    assert_eq!(replayed["imported_luts"], json!([]));
    assert!(f.tsx().contains(&format!(r#""file":{path:?}"#)));
}

#[test]
fn grade_with_a_valid_preset_keeps_its_original_pixels() {
    let f = Fixture::new();
    let source = r#"<timeline aspect="16:9"><track id="picture">
        <clip id="target" src="source" start={0} end={1}
            colorGrade={{saturation:0.5,lut:{preset:"warm",intensity:0.65}}}/>
        </track></timeline>"#;
    let render = |out| {
        let report = f.json(&["look", "$project", "--at", "0.5", "--width", "160", "--out", out]);
        fs::read(f.path(report["frames"][0]["frame"].as_str().unwrap())).unwrap()
    };
    f.write("grade.tsx", &source.replace(r#",lut:{preset:"warm",intensity:0.65}"#, ""));
    f.json(&["source", "apply", "$project", "grade.tsx"]);
    let without_preset = render("without-preset");
    f.write("grade.tsx", source);
    f.json(&["source", "apply", "$project", "grade.tsx"]);
    let preset = render("preset");
    assert_ne!(preset, without_preset);
    // Older Plastic resolves an explicit valid preset before a redundant file.
    f.write("grade.tsx", &source.replace(r#"preset:"warm""#, r#"preset:"warm",file:"absent.cube""#));
    let report = f.json(&["source", "apply", "$project", "grade.tsx"]);
    assert!(report["diagnostics"].as_array().unwrap().iter().any(|row| {
        row["severity"] == "warning"
            && row["message"].as_str().unwrap().contains("colorGrade.lut.file")
    }), "{report}");
    assert_eq!(render("redundant-file"), preset);
}

#[test]
fn malformed_grade_keeps_valid_nested_fields_and_renders_them() {
    let f = Fixture::new();
    f.write(
        "grade.tsx",
        r#"<timeline aspect="16:9"><track id="picture">
        <clip id="target" src="source" start={0} end={1}
          colorGrade={{wheels:{lift:{r:"bad",g:0.1},gamma:false},
                       saturation:0,curves:{red:"bad",master:[[0,0.2],[1,0.8]]},
                       lut:{preset:42}}}/>
        </track></timeline>"#,
    );
    let saved = f.source();
    let checked = f.json(&["source", "check", "$project", "grade.tsx"]);
    assert_eq!(checked["ok"], true);
    let result = f.json(&["source", "apply", "$project", "grade.tsx"]);
    assert_eq!(result["applied"], true);
    for diagnostic in [
        "colorGrade.wheels.lift.r",
        "colorGrade.wheels.gamma",
        "colorGrade.curves.red",
        "colorGrade.lut.preset",
    ] {
        for report in [&checked, &result] {
            assert!(
                report["diagnostics"].as_array().unwrap().iter().any(|row| {
                    row["severity"] == "warning"
                        && row["message"].as_str().unwrap().contains(diagnostic)
                }),
                "{report}"
            );
        }
    }
    assert_ne!(f.source(), saved);
    let tsx = plastic_core::tsx::parse(&f.tsx()).unwrap();
    let grade = &tsx.root.children[0].children[0].props["colorGrade"];
    assert_eq!(grade["saturation"].as_f64(), Some(0.0));
    assert!((grade["wheels"]["lift"]["g"].as_f64().unwrap() - 0.1).abs() < 1e-5);
    assert_eq!(grade["curves"]["master"].as_array().unwrap().len(), 2);
    assert_eq!(grade["curves"]["red"], json!([]));
    assert!(grade.get("lut").is_none());
    let preview = f.json(&[
        "look",
        "$project",
        "--at",
        "0.5",
        "--width",
        "160",
        "--stats",
        "--compare",
        "--out",
        "grade-proof",
    ]);
    let frame = &preview["frames"][0];
    assert!(
        frame["before_stats"]["saturation"]["mean"]
            .as_f64()
            .unwrap()
            > 0.05,
        "{frame}"
    );
    assert!(
        frame["stats"]["saturation"]["mean"].as_f64().unwrap() < 0.002,
        "{frame}"
    );
    assert!(f.tsx().contains("// ! warning: malformed colorGrade"));
}

#[test]
fn background_diary_records_real_sandbox_boots_and_skips_warm_cache_hits() {
    let f = Fixture::new();
    let graphic = f.json(&[
        "graphic",
        "$project",
        "graphic.tsx",
        "--at",
        "0",
        "--duration",
        "0.2",
    ]);
    let graphic_id = graphic["media"].as_str().unwrap();
    for (name, expected_boots, broken) in [
        ("cold.mp4", 1, false),
        ("warm.mp4", 0, false),
        ("failed.mp4", 1, true),
    ] {
        let mut command = f.command();
        if broken {
            command.env("PLASTIC_CHROME", "/usr/bin/false");
        }
        command.args(
            [
                "--json",
                "export",
                "$project",
                name,
                "--no-wait",
                "--size",
                "160x90",
                "--to",
                "0.15",
                "--code-workers",
                "1",
            ]
            .map(|arg| f.expand(arg)),
        );
        let job = parse_json(&passed(command.output().unwrap()));
        let id = job["jobId"].as_str().unwrap();
        let deadline = Instant::now() + Duration::from_secs(120);
        let status = loop {
            let status = f.json(&["jobs", "status", id]);
            if status["state"] != "running" {
                break status;
            }
            assert!(Instant::now() < deadline, "{status}");
            std::thread::sleep(Duration::from_millis(50));
        };
        let log = fs::read_to_string(status["logPath"].as_str().unwrap()).unwrap();
        let outcome = if broken { "failed" } else { "succeeded" };
        assert_eq!(
            status["state"],
            if broken { "failed" } else { "done" },
            "{status}\n{log}"
        );
        if broken {
            assert!(!f.path(name).exists());
        } else {
            assert!(f.path(name).metadata().unwrap().len() > 0);
        }
        let events: Vec<Value> = log
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect();
        let boots: Vec<_> = events
            .iter()
            .filter(|e| e["event"] == "export.code_sandbox.boot")
            .collect();
        assert_eq!(boots.len(), expected_boots, "{log}");
        for boot in boots {
            assert_eq!(boot["media"], graphic_id);
            assert_eq!(boot["outcome"], outcome);
            assert!(boot["elapsed_ms"].is_u64(), "{boot}");
        }
        assert_eq!(events.last().unwrap()["outcome"], outcome);

        // The render worker has its own process group and Playwright detaches
        // Chrome again. Match the job's private path in both command lines.
        let log_path = std::path::Path::new(status["logPath"].as_str().unwrap());
        let job_path = log_path.parent().unwrap().to_string_lossy();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let listing = passed(Command::new("/bin/ps")
                .args(["-ww", "-axo", "pid=,stat=,command="]).output().unwrap());
            let owned: Vec<_> = listing.lines().filter(|line| {
                let state = line.split_whitespace().nth(1);
                state.is_some_and(|s| !s.starts_with('Z')) && line.contains(job_path.as_ref())
            }).collect();
            if owned.is_empty() {
                break;
            }
            assert!(Instant::now() < deadline, "export processes survived: {owned:?}");
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

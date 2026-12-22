#[path = "../../../parity/contracts/support.rs"]
mod support;

use plastic_core::layout::{Binding, Preset};
use plastic_core::model::{Content, Gain, Item, Media, MediaKind, Project, Track, TrackKind};
use plastic_core::time::Time;
use serde_json::{Value, json};
use std::fs;
use support::{Fixture, Scratch, parse_json, passed};

fn warnings(report: &Value, phrase: &str) -> Vec<String> {
    report["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["severity"] == "warning")
        .filter(|row| row["message"].as_str().unwrap().contains(phrase))
        .filter_map(|row| row["item"].as_str().map(str::to_owned))
        .collect()
}

#[test]
fn verify_reports_compatible_issues_and_counts_without_saving() {
    let f = Fixture::new();
    let mut p = Project::load(&f.project).unwrap();
    let clip = &mut p.tracks[1].items[0];
    clip.id = "overread".into();
    clip.end = Time::from_millis(6000);
    p.tracks[0].items[0]
        .unsupported
        .insert("fixtureUnknownEffect".into(), json!(true));
    p.media.insert(
        "unused".into(),
        Media {
            name: "Unused".into(),
            path: Default::default(),
            kind: MediaKind::Code {
                source: "export default () => null".into(),
                width: 10,
                height: 10,
                assets: Default::default(),
            },
        },
    );
    p.save(&f.project).unwrap();
    let saved = fs::read(f.project.join("project.json")).unwrap();
    let output = f.output(&["--json", "verify", "$project"], None);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let report = parse_json(std::str::from_utf8(&output.stdout).unwrap());
    assert_eq!(report["id"], p.id);
    assert_eq!(report["ok"], false);
    let issues = report["issues"].as_array().unwrap();
    assert_eq!(
        report["errors"],
        issues.iter().filter(|i| i["severity"] == "error").count()
    );
    assert_eq!(
        report["warnings"],
        issues.iter().filter(|i| i["severity"] == "warning").count()
    );
    assert!(issues.iter().any(|i| {
        i["severity"] == "warning"
            && i["description"]
                .as_str()
                .unwrap()
                .contains("code media unused")
    }));
    assert!(
        issues
            .iter()
            .any(|i| i["severity"] == "error" && i["itemIds"] == json!(["overread"]))
    );
    assert!(
        issues
            .iter()
            .any(|i| i["severity"] == "error" && i["ruleId"] == "project-structure")
    );
    assert!(
        issues
            .iter()
            .all(|i| i["ruleId"].is_string() && i["suggestion"].is_string())
    );
    for key in [
        "problems",
        "findings",
        "joins",
        "unsupported",
        "fixed_joins",
    ] {
        assert!(report.get(key).is_some(), "{key}: {report}");
    }
    assert_eq!(fs::read(f.project.join("project.json")).unwrap(), saved);
}

#[test]
fn verify_adds_the_same_fields_for_cli_and_mcp_join_repair() {
    let f = Fixture::new();
    let manifest = f.project.join("project.json");
    let before = fs::read(&manifest).unwrap();
    let cli = f.json(&["verify", "$project", "--fix-joins"]);
    let request = json!({
        "jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": "verify_timeline", "arguments": {"project": f.project, "fixJoins": true}},
    });
    let reply = parse_json(&passed(f.output(&["mcp"], Some(&format!("{request}\n")))));
    assert_eq!(reply["result"]["isError"], false, "{reply}");
    let mcp = parse_json(reply["result"]["content"][0]["text"].as_str().unwrap());
    assert_eq!(mcp, cli);
    assert_eq!(cli["ok"], true);
    assert_eq!(cli["id"], Project::load(&f.project).unwrap().id);
    assert_eq!(cli["errors"], 0);
    assert_eq!(cli["warnings"], cli["issues"].as_array().unwrap().len());
    for key in ["problems", "findings", "unsupported", "joins", "fixed_joins", "healed_joins", "faded_joins"] {
        assert!(cli[key].is_array(), "{key}: {cli}");
    }
    for key in ["join_check_errors", "skipped_joins"] {
        assert!(cli[key].is_object(), "{key}: {cli}");
    }
    assert!(cli["revision"].is_string());
    assert_eq!(cli["duration_before"], cli["duration"]);
    assert_eq!(fs::read(manifest).unwrap(), before);
}

#[test]
fn verify_detects_unlabeled_background_audio_but_not_dialogue_or_silent_items() {
    let f = Fixture::new();
    let mut p = Project::load(&f.project).unwrap();
    for (id, name) in [("bed", "Texture"), ("voice", "dialogue take"), ("fx", "Sound-Effects Buzz")] {
        p.media.insert(
            id.into(),
            Media {
                name: name.into(),
                path: f.path("clip.mp4"),
                kind: MediaKind::Audio {
                    duration: Time::from_millis(3000),
                },
            },
        );
    }
    p.tracks[1].items[0].end = Time::from_millis(3000);
    let audio = |id: &str, media: &str, from, to| Item {
        id: id.into(),
        name: id.into(),
        start: Time::from_millis(from),
        end: Time::from_millis(to),
        content: Content::Audio {
            media: media.into(),
            src_in: Time::ZERO,
            gain: Gain::UNITY,
            speed: Default::default(),
        },
        hidden: false,
        z_index: 0.0,
        unsupported: Default::default(),
    };
    p.tracks.push(Track {
        id: "audio-1".into(),
        name: "Audio 1".into(),
        kind: TrackKind::Audio,
        visible: true,
        muted: false,
        locked: false,
        solo: false,
        unsupported: Default::default(),
        items: vec![
            audio("intro", "bed", 0, 500),
            audio("dialogue", "voice", 500, 1500),
            audio("ending", "bed", 1500, 3000),
        ],
    });
    let mut muted = audio("muted", "bed", 500, 1500);
    if let Content::Audio { gain, .. } = &mut muted.content {
        gain.muted = Some(true);
    }
    p.tracks.push(Track {
        id: "audio-2".into(),
        name: "Audio 2".into(),
        kind: TrackKind::Audio,
        visible: true,
        muted: false,
        locked: false,
        solo: false,
        unsupported: Default::default(),
        items: vec![muted, audio("effect", "fx", 500, 1500)],
    });
    p.save(&f.project).unwrap();
    let report = f.json(&["verify", "$project"]);
    assert!(
        report["issues"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["description"] == "music does not cover the picture from 0.500s to 1.500s"),
        "{report}"
    );
    p.tracks
        .iter_mut()
        .find(|t| t.id == "audio-1")
        .unwrap()
        .items
        .retain(|i| i.id == "dialogue");
    p.save(&f.project).unwrap();
    let report = f.json(&["verify", "$project"]);
    assert!(
        !report["findings"].to_string().contains("music"),
        "{report}"
    );
}

#[test]
fn verify_checks_slot_occlusion_across_the_whole_cutaway() {
    let f = Fixture::new();
    let mut p = Project::load(&f.project).unwrap();
    p.tracks.remove(0);
    p.tracks[0].id = "main".into();
    p.tracks[0].items[0].end = Time::from_millis(3000);
    let mut broll = p.tracks[0].clone();
    broll.id = "b-roll".into();
    broll.name = "B-roll".into();
    let broll_item = &mut broll.items[0];
    broll_item.id = "cutaway".into();
    broll_item.start = Time::from_millis(500);
    broll_item.end = Time::from_millis(2500);
    p.tracks.push(broll);
    let slot = |track_id: &str, slot_index| Binding {
        track_id: track_id.into(),
        slot_index,
    };
    let control = |id: &str, from, to, broll_slot| Item {
        id: id.into(),
        name: id.into(),
        start: Time::from_millis(from),
        end: Time::from_millis(to),
        content: Content::LayoutSwitch {
            preset: Preset::SplitHorizontal,
            slots: vec![slot("main", 0), slot("b-roll", broll_slot)],
        },
        hidden: false,
        z_index: 0.0,
        unsupported: Default::default(),
    };
    p.tracks.push(Track {
        id: "layout".into(),
        name: "Layout".into(),
        kind: TrackKind::Layout,
        visible: true,
        muted: false,
        locked: false,
        solo: false,
        unsupported: Default::default(),
        items: vec![control("same-slot", 0, 3000, 0)],
    });
    let verify = |p: &Project| {
        p.save(&f.project).unwrap();
        warnings(
            &f.json(&["verify", "$project"]),
            "is hidden behind main video",
        )
    };
    assert_eq!(verify(&p), ["cutaway"]);
    p.tracks.last_mut().unwrap().items = vec![control("separate", 0, 3000, 1)];
    assert!(verify(&p).is_empty());
    p.tracks.last_mut().unwrap().items = vec![
        control("covered-most-of-the-time", 0, 2175, 0),
        control("visible-at-the-end", 2175, 3000, 1),
    ];
    assert!(verify(&p).is_empty());
}

#[test]
fn verify_uses_fitted_title_size_and_caption_preset_size() {
    let f = Fixture::new();
    let title = "M".repeat(180);
    f.write("text.tsx", &format!(r#"<timeline aspect="16:9">
        <track id="titles"><text id="fitted" start={{0}} end={{1}} textContent="{title}" fontSize={{70}} />
        <text id="short" start={{1}} end={{2}} textContent="Short" fontSize={{70}} /></track>
        <track id="captions" kind="caption"><caption id="small-preset" start={{0}} end={{1}} captionText="Small" captionPosition="center" transform={{{{x:0,y:0,scale:0.02}}}} />
        <caption id="normal-preset" start={{1}} end={{2}} captionText="Normal" captionPosition="center" transform={{{{x:0,y:0,scale:1}}}} /></track>
        <track id="picture"><clip id="picture" src="source" start={{0}} end={{2.5}} /></track>
    </timeline>"#));
    f.json(&["source", "apply", "$project", "text.tsx"]);
    let report = f.json(&["verify", "$project"]);
    let mut small = warnings(&report, "legibility floor");
    small.sort();
    assert_eq!(small, ["fitted", "small-preset"], "{report}");
}

#[test]
fn import_drops_only_orphan_legacy_text_and_keeps_referenced_titles() {
    let scratch = Scratch::new();
    let dir = &scratch.0;
    let bundle = dir.join("legacy.bundle");
    fs::create_dir(&bundle).unwrap();
    let path = bundle.join("project.json");
    let data = json!({
        "format":plastic_core::format_ids::BUNDLE_FORMAT, "version":1, "media":[],
        "project":{"id":"legacy","name":"Legacy","aspectRatio":"16:9",
            "tracks":[{"id":"video","type":"video","name":"Video","order":0}],
            "timelineItems":[
                {"id":"legacy-title","type":"text","trackId":"video","mediaItemId":"referenced","startTime":0,"endTime":1},
                {"id":"inline-title","type":"text","trackId":"video","mediaItemId":"referenced","startTime":1,"endTime":2,"textContent":"Inline wins"}
            ],
            "media":[
                {"id":"orphan","data":{"type":"text","content":"Do not import me","fileName":"Orphan"}},
                {"id":"referenced","data":{"type":"text","content":"Legacy stays","fileName":"Title"}}
            ]
        }
    });
    let saved = serde_json::to_vec(&data).unwrap();
    fs::write(&path, &saved).unwrap();
    let report = parse_json(&passed(
        std::process::Command::new(env!("CARGO_BIN_EXE_plastic"))
            .current_dir(dir)
            .env("HOME", dir)
            .env("TMPDIR", dir)
            .args([
                "--json",
                "import",
                "legacy.bundle",
                "--out",
                "imported.plastic",
            ])
            .output()
            .unwrap(),
    ));
    assert_eq!(
        report["warnings"],
        json!(["unused legacy text media orphan was omitted"])
    );
    let imported = Project::load(&dir.join("imported.plastic")).unwrap();
    assert!(imported.media.is_empty());
    let titles: Vec<_> = imported.tracks[0]
        .items
        .iter()
        .map(|i| match &i.content {
            Content::Text { text, .. } => text.as_str(),
            other => panic!("not a title: {other:?}"),
        })
        .collect();
    assert_eq!(titles, ["Legacy stays", "Inline wins"]);
    assert_eq!(fs::read(path).unwrap(), saved);
}

#[test]
fn verify_names_each_ramped_clip_the_audio_join_check_skips() {
    let f = Fixture::new();
    let mut p = Project::load(&f.project).unwrap();
    p.media.insert("voice".into(), Media { name: "voice".into(), path: f.path("clip.mp4"), kind: MediaKind::Audio { duration: Time::from_millis(3000) } });
    let keys = [plastic_core::model::Keyframe { time: Time::ZERO, value: 1.0, ease: None }, plastic_core::model::Keyframe { time: Time::from_millis(1000), value: 0.5, ease: None }];
    let mut speed = plastic_core::model::Speed { ramp: Some(plastic_core::fx::Keys::new(&keys).unwrap()), ..Default::default() };
    speed.settle(Time::ZERO, Time::from_millis(1000));
    let audio = |id: &str, from, speed| Item {
        id: id.into(), name: id.into(), start: Time::from_millis(from), end: Time::from_millis(from + 1000),
        content: Content::Audio { media: "voice".into(), src_in: Time::ZERO, gain: Gain::UNITY, speed },
        hidden: false, z_index: 0.0, unsupported: Default::default(),
    };
    p.tracks.push(Track {
        id: "audio-1".into(), name: "Audio 1".into(), kind: TrackKind::Audio, visible: true, muted: false, locked: false, solo: false,
        unsupported: Default::default(), items: vec![audio("ramped", 0, speed), audio("steady", 1000, Default::default())],
    });
    p.save(&f.project).unwrap();
    let report = f.json(&["verify", "$project"]);
    let messages: Vec<_> = report["findings"].as_array().unwrap().iter()
        .filter_map(|row| row["message"].as_str().filter(|m| m.contains("speed ramp")).map(str::to_owned)).collect();
    assert_eq!(messages, ["clip ramped has a speed ramp; the audio join check skipped it"], "{report}");
}

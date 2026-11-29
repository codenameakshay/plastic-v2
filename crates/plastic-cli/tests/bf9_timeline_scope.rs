#[path = "../../../parity/contracts/support.rs"]
mod support;

use plastic_core::model::{Canvas, Content, Gain, Item, Media, MediaKind, Project, Track, TrackKind};
use plastic_core::time::Time;
use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{Duration, Instant};
use support::{Scratch, parse_json, passed, run};

struct Edit {
    scratch: Scratch,
    path: PathBuf,
}

impl Edit {
    fn new() -> Self {
        let scratch = Scratch::new();
        for dir in ["home", "library", "bin"] {
            fs::create_dir(scratch.0.join(dir)).unwrap();
        }
        let path = scratch.0.join("library/test with spaces.plastic");
        Self { scratch, path }
    }

    fn file(&self, path: &str) -> PathBuf {
        self.scratch.0.join(path)
    }

    fn command(&self) -> Command {
        let path = std::env::join_paths(std::iter::once(self.file("bin")).chain(
            std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()),
        )).unwrap();
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_plastic"));
        cmd.current_dir(&self.scratch.0)
            .env("HOME", self.file("home"))
            .env("TMPDIR", &self.scratch.0)
            .env("PLASTIC_HOME", support::repo())
            .env("PLASTIC_LIBRARY", self.file("library"))
            .env("PLASTIC_MCP_TIMEOUT_SECS", "30")
            .env("BF9_WHISPER_LOG", self.file("whisper.log"))
            .env("PATH", path)
            .env_remove("PLASTIC_WRITER");
        cmd
    }

    fn cli(&self, subcommands: &[&str], args: &[&str], stdin: Option<&str>) -> Output {
        run(self.command().args(subcommands).arg(&self.path).args(args), stdin)
    }

    fn mcp(&self, tool: &str, mut args: Value) -> Value {
        args["project"] = json!(self.path);
        self.mcp_request("tools/call", json!({"name":tool, "arguments":args}))
    }

    fn mcp_request(&self, method: &str, params: Value) -> Value {
        let input = json!({"jsonrpc":"2.0", "id":1, "method":method, "params":params});
        let out = passed(run(self.command().arg("mcp"), Some(&format!("{input}\n"))));
        let out = parse_json(&out);
        assert_eq!(out["id"], 1, "{out}");
        out["result"].clone()
    }
}

fn time(seconds: f64) -> Time {
    Time::try_from_secs(seconds).unwrap()
}

fn item(id: &str, start: f64, end: f64, content: Content) -> Item {
    Item {
        id: id.into(), name: id.into(), start: time(start), end: time(end), content,
        hidden: false, z_index: 0.0, unsupported: Default::default(),
    }
}

fn title(id: &str, start: f64, end: f64, text: &str) -> Item {
    item(id, start, end, Content::Text { text: text.into(), style: Default::default(), look: Default::default() })
}

fn track(id: &str, name: &str, kind: TrackKind, items: Vec<Item>) -> Track {
    Track { id: id.into(), name: name.into(), kind, items,
        visible: true, muted: false, locked: false, solo: false, unsupported: Default::default(),
    }
}

fn project(tracks: Vec<Track>) -> Project {
    Project {
        id: "bf9".into(), name: "BF9 synthetic edit".into(),
        canvas: Canvas { width: 1920, height: 1080, fps: 30, sample_rate: 48_000 },
        media: Default::default(), tracks, provenance: None, markers: Vec::new(),
    }
}

fn text_elements(source: &str) -> Vec<&str> {
    source.match_indices("      <text").map(|(start, _)| {
        let (_, end) = source[start..].split_once("/>").unwrap();
        &source[start..source.len() - end.len()]
    }).collect()
}

fn excerpt_fixture(edit: &Edit) {
    project(vec![
        track("titles", "Main Titles", TrackKind::Video, vec![
            title("left-boundary", 230.0, 231.9, "off screen"),
            title("left-overlap", 231.2, 232.1, "Cutaway (review)"),
            title("inside", 232.1001, 232.2, "new title"),
            title("whole-window", 231.0, 234.0, "overlay"),
            title("right-overlap", 232.9, 233.8, "transition"),
            title("right-boundary", 233.0, 234.0, "outro"),
        ]),
        track("other", "Other Titles", TrackKind::Video, vec![
            title("different-track", 232.0, 232.25, "Cutaway (review)"),
        ]),
    ]).save_new(&edit.path).unwrap();
}

#[test]
fn bf9_print_filters_overlapping_items_without_retiming_or_replacing_the_timeline() {
    let edit = Edit::new();
    excerpt_fixture(&edit);
    let full = passed(edit.cli(&["source", "print"], &["--tsx"], None));
    let saved = fs::read(edit.path.join("project.json")).unwrap();
    let tools = edit.mcp_request("tools/list", json!({}));
    let schema = |name| {
        let tool = tools["tools"].as_array().unwrap().iter().find(|tool| tool["name"] == name).unwrap();
        &tool["inputSchema"]["properties"]
    };
    let print = schema("print_timeline");
    assert_eq!(print["from_time"]["type"], "number");
    assert_eq!(print["to_time"]["type"], "number");
    assert_eq!(print["tracks"]["items"]["type"], "string");
    assert_eq!(print["grep"]["type"], "string");
    for tool in ["verify", "verify_timeline"] {
        let verify = schema(tool);
        assert_eq!(verify["from_time"]["type"], "number");
        assert_eq!(verify["to_time"]["type"], "number");
        assert_eq!(verify["no_retakes"]["type"], "boolean");
    }
    let args = ["--from-time", "231.9", "--to-time", "233", "--tracks", "Main Titles"];
    let cli = passed(edit.cli(&["source", "print"], &args, None));
    let filters = json!({"from_time":231.9, "to_time":233.0, "tracks":["Main Titles"]});
    let mcp = edit.mcp("print_timeline", filters.clone());
    assert_eq!(mcp["isError"], false, "{mcp}");
    assert_eq!(mcp["content"][0]["text"], cli);
    assert!(cli.starts_with("// plastic:excerpt"));
    let expected_ids = ["left-overlap", "inside", "whole-window", "right-overlap"];
    let full_items = text_elements(&full);
    let expected: Vec<_> = expected_ids.iter().map(|id| {
        *full_items.iter().find(|line| line.contains(&format!("id=\"{id}\""))).unwrap()
    }).collect();
    assert_eq!(text_elements(&cli), expected);
    assert!(expected[1].contains("start={232.1001}") && expected[1].contains("end={232.2}"));
    assert!(expected[2].contains("start={231.0}") && expected[2].contains("end={234.0}"));
    let continuation = edit.mcp("print_timeline", json!({"from_time":231.9,"to_time":233.0,
        "tracks":["titles"],"from":5,"lines":2}));
    assert_eq!(continuation["isError"], false, "{continuation}");
    assert!(continuation["content"][0]["text"].as_str().unwrap().starts_with("// plastic:excerpt"));
    let selected = edit.mcp("print_timeline", json!({"from_time":231.9,"to_time":233.0,
        "tracks":["titles","other"]}));
    assert_eq!(text_elements(selected["content"][0]["text"].as_str().unwrap()).len(), 5);
    let invalid = edit.mcp("print_timeline", json!({"from_time":233.0, "to_time":231.9}));
    assert_eq!(invalid["isError"], true);
    assert!(invalid["content"][0]["text"].as_str().unwrap().contains("to_time must be after from_time"));

    let denied = edit.cli(&["source", "apply"], &["-"], Some(&cli));
    assert_eq!(denied.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&denied.stderr).contains("read-only timeline excerpt"));
    let denied = edit.mcp("apply_timeline", json!({"source":cli}));
    assert_eq!(denied["isError"], true);
    assert!(denied["content"][0]["text"].as_str().unwrap().contains("read-only timeline excerpt"));
    let current = Project::load(&edit.path).unwrap();
    let direct = plastic_core::tsx::apply(Some(&current), &current, &cli, &edit.path, true);
    assert!(direct.err().unwrap().to_string().contains("root must be <timeline>"));
    assert_eq!(fs::read(edit.path.join("project.json")).unwrap(), saved);

    let rev = cli.lines().find_map(|line| line.strip_prefix("// plastic:rev ")).unwrap();
    let anchor = expected[1];
    let applied = edit.mcp("apply_timeline", json!({"rev":rev, "edits":[
        {"oldText":anchor, "newText":anchor.replace("new title", "revised title")}
    ]}));
    assert_eq!(applied["isError"], false, "{applied}");
    let current = Project::load(&edit.path).unwrap();
    assert_eq!(current.item_count(), 7);
    let edited = current.tracks[0].items.iter().find(|item| item.id == "inside").unwrap();
    assert!(matches!(&edited.content, Content::Text { text, .. } if text == "revised title"));
}

#[test]
fn bf9_grep_finds_literal_text_without_a_shell_search() {
    let edit = Edit::new();
    excerpt_fixture(&edit);
    let cli = passed(edit.cli(&["source", "print"], &["--grep", "CUTAWAY (review)"], None));
    let mcp = edit.mcp("print_timeline", json!({"grep":"CUTAWAY (review)"}));
    assert_eq!(mcp["isError"], false, "{mcp}");
    assert_eq!(mcp["content"][0]["text"], cli);
    let items = text_elements(&cli);
    assert_eq!(items.len(), 2, "{cli}");
    assert!(items[0].contains("id=\"left-overlap\""));
    assert!(items[1].contains("id=\"different-track\""));
    let combined = edit.mcp("print_timeline", json!({
        "grep":"cutaway (review)", "from_time":232.1, "tracks":["titles"]
    }));
    assert_eq!(combined["isError"], false, "{combined}");
    assert!(text_elements(combined["content"][0]["text"].as_str().unwrap()).is_empty());
}

fn wave(path: &Path) {
    const RATE: u32 = 48_000;
    const DATA: u32 = 8 * RATE * 2;
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(DATA + 36).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16_u32.to_le_bytes());
    bytes.extend_from_slice(&[1, 0, 1, 0]);
    bytes.extend_from_slice(&RATE.to_le_bytes());
    bytes.extend_from_slice(&(RATE * 2).to_le_bytes());
    bytes.extend_from_slice(&[2, 0, 16, 0]);
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&DATA.to_le_bytes());
    for sample in 0..DATA / 2 {
        let amplitude: i16 = if sample % 120 < 60 { 8000 } else { -8000 };
        bytes.extend_from_slice(&amplitude.to_le_bytes());
    }
    fs::write(path, bytes).unwrap();
}

fn verify_fixture(edit: &Edit) {
    let model = edit.file("home/Library/Application Support/plastic/models/ggml-large-v3-turbo-q5_0.bin");
    fs::create_dir_all(model.parent().unwrap()).unwrap();
    fs::write(model, b"fake model").unwrap();
    let decoder = edit.file("bin/whisper-cli");
    fs::write(&decoder, r#"#!/bin/bash
set -euo pipefail
printf 'decode\n' >> "$BF9_WHISPER_LOG"
exit 37
"#).unwrap();
    fs::set_permissions(&decoder, fs::Permissions::from_mode(0o700)).unwrap();
    let audio = |id: &str, start, end, src_in, media: &str| {
        item(id, start, end, Content::Audio { media: media.into(), src_in: time(src_in),
            gain: Gain::UNITY, speed: Default::default() })
    };
    let mut filler: Vec<_> = (0..800).map(|second| {
        let mut i = title(&format!("filler-{second}"), f64::from(second), f64::from(second + 1), "");
        i.hidden = true;
        i
    }).collect();
    filler.push(title("local-empty-title", 231.9, 232.05, ""));
    let mut saved = project(vec![
        track("titles", "Titles", TrackKind::Video, filler),
        track("dialogue", "Dialogue", TrackKind::Audio, vec![
            audio("local-left", 230.0, 232.0, 1.0, "local"),
            audio("local-right", 232.0, 234.0, 4.0, "local"),
            audio("remote-left", 768.0, 770.0, 1.0, "remote"),
            audio("remote-right", 770.0, 772.0, 4.0, "remote"),
        ]),
    ]);
    for id in ["local", "remote"] {
        let path = edit.file(&format!("{id}.wav"));
        wave(&path);
        saved.media.insert(id.into(), Media { path, name: id.into(),
            kind: MediaKind::Audio { duration: time(8.0) } });
    }
    saved.save_new(&edit.path).unwrap();
}

fn retake_errors(report: &Value) -> Vec<&str> {
    report["findings"].as_array().unwrap().iter()
        .filter_map(|f| f["message"].as_str()?.strip_prefix("could not check retakes for "))
        .filter_map(|message| message.split_once(':').map(|(media, _)| media)).collect()
}

#[test]
fn bf9_verify_limits_joins_and_can_skip_whisper_on_a_long_project() {
    let edit = Edit::new();
    verify_fixture(&edit);
    let log = edit.file("whisper.log");
    let verify = |args: &[&str]| parse_json(&passed(edit.cli(&["--json", "verify"], args, None)));
    let saved = fs::read(edit.path.join("project.json")).unwrap();
    let bounds = ["--from-time", "231.9", "--to-time", "232.1"];
    let args = ["--from-time", "231.9", "--to-time", "232.1", "--no-retakes"];
    let started = Instant::now();
    let fast = verify(&args);
    let elapsed = started.elapsed();
    assert!(elapsed < Duration::from_secs(20), "scoped verify took {elapsed:?}");
    eprintln!("800-second project, 0.2-second scoped verify: {elapsed:?}");
    assert!(!log.exists(), "scoped verify started Whisper despite --no-retakes");
    assert_eq!(fast["scope"], json!({"from_time":231.9, "to_time":232.1, "retakes":false}));
    assert_eq!(fast["duration"], 800.0);
    assert!(retake_errors(&fast).is_empty());
    let joins = fast["joins"].as_array().unwrap();
    assert_eq!(joins.iter().map(|join| (&join["item"], &join["timeline_time"])).collect::<Vec<_>>(),
        [(&json!("local-left"), &json!(232.0)), (&json!("local-right"), &json!(232.0))]);
    let findings = fast["findings"].as_array().unwrap();
    assert!(findings.iter().any(|f| f["item"] == "local-empty-title"));
    assert!(!findings.iter().any(|f| f["item"] == "filler-770"));

    for tool in ["verify", "verify_timeline"] {
        let reply = edit.mcp(tool, json!({"from_time":231.9,"to_time":232.1,"no_retakes":true}));
        assert_eq!(reply["isError"], false, "{reply}");
        assert_eq!(parse_json(reply["content"][0]["text"].as_str().unwrap()), fast);
    }
    assert!(!log.exists(), "MCP started Whisper despite no_retakes");
    let ranged = verify(&bounds);
    assert_eq!(retake_errors(&ranged), ["local"]);
    let ranged_calls = fs::read_to_string(&log).unwrap().lines().count();
    assert!(ranged_calls > 0);
    let full = verify(&[]);
    assert_eq!(retake_errors(&full), ["local", "remote"]);
    let full_calls = fs::read_to_string(&log).unwrap().lines().count();
    assert!(full_calls > ranged_calls);
    assert!(full["joins"].as_array().unwrap().iter().any(|join| join["item"] == "remote-right"));
    assert!(full["findings"].as_array().unwrap().iter().any(|finding| finding["item"] == "filler-770"));
    let full_without_whisper = verify(&["--no-retakes"]);
    assert!(retake_errors(&full_without_whisper).is_empty());
    assert_eq!(full_without_whisper["joins"], full["joins"]);
    assert_eq!(fs::read_to_string(&log).unwrap().lines().count(), full_calls);
    // Scoped fixJoins is valid since BF12; allowHeal without fixJoins is still rejected before any write.
    let invalid = edit.mcp("verify_timeline", json!({"from_time":231.9,"allowHeal":true}));
    assert_eq!(invalid["isError"], true);
    assert_eq!(fs::read(edit.path.join("project.json")).unwrap(), saved);
}

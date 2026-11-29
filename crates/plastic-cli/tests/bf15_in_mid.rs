#[path = "../../../parity/contracts/support.rs"]
mod support;

use plastic_core::model::{CaptionStyle, Content, Gain, Item, Media, MediaKind, Project, TrackKind, Word};
use plastic_core::time::Time;
use serde_json::Value;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::Command;
use support::{Fixture, passed};

fn ms(value: i64) -> Time { Time::from_millis(value) }

fn audio(id: &str, start: i64, end: i64, src_in: i64, media: &str) -> Item {
    Item {
        id: id.into(), name: id.into(), start: ms(start), end: ms(end), hidden: false,
        z_index: 0.0, unsupported: Default::default(),
        content: Content::Audio { media: media.into(), src_in: ms(src_in), gain: Gain::UNITY, speed: Default::default() },
    }
}

fn project_with_floor(f: &Fixture, floor: f64) -> Project {
    let voice = f.path("voice.wav");
    let prior = f.path("prior.wav");
    let amp = |db: i32| std::f64::consts::SQRT_2 * 10_f64.powf(f64::from(db) / 20.0);
    let synth = |path: &std::path::Path, intervals: &str| {
        let source = format!("aevalsrc={floor}*sin(2*PI*1300*t)+sin(2*PI*440*t)*({}*({intervals})):s=48000:d=2", amp(-39));
        passed(Command::new("ffmpeg").args(["-nostdin", "-y", "-v", "error", "-f", "lavfi", "-i", &source,
            "-c:a", "pcm_f32le"]).arg(path).output().unwrap());
    };
    synth(&voice, "between(t\\,0.31\\,0.79999)+between(t\\,0.99\\,1.21999)");
    synth(&prior, "between(t\\,0.10\\,0.39999)");
    let mut p = Project::load(&f.project).unwrap();
    p.tracks.truncate(1);
    p.tracks[0].kind = TrackKind::Audio;
    p.tracks[0].items = vec![audio("left", 0, 500, 0, "prior"), audio("right", 500, 1310, 590, "voice")];
    p.media.insert("voice".into(), Media { name: "Voice".into(), path: voice, kind: MediaKind::Audio { duration: ms(2000) } });
    p.media.insert("prior".into(), Media { name: "Prior".into(), path: prior, kind: MediaKind::Audio { duration: ms(2000) } });
    p.save(&f.project).unwrap();
    p
}

fn project(f: &Fixture) -> Project {
    project_with_floor(f, std::f64::consts::SQRT_2 * 10_f64.powf(-70.0 / 20.0))
}

fn write_bf20_voice(f: &Fixture, source: &str) {
    passed(Command::new("ffmpeg").args([
        "-nostdin", "-y", "-v", "error", "-f", "lavfi", "-i", source,
        "-c:a", "pcm_f32le",
    ]).arg(f.path("voice.wav")).output().unwrap());
}

fn bf20_room_tone_project(f: &Fixture) -> Project {
    let floor = std::f64::consts::SQRT_2 * 10_f64.powf(-75.0 / 20.0);
    let room = std::f64::consts::SQRT_2 * 10_f64.powf(-55.0 / 20.0);
    let loud = std::f64::consts::SQRT_2 * 10_f64.powf(-39.0 / 20.0);
    let source = format!(
        "aevalsrc={floor}*sin(2*PI*1300*t)+({room}*sin(2*PI*440*t))*between(t\\,0.40\\,1.40)+({loud}*sin(2*PI*700*t))*between(t\\,1.48\\,1.80):s=48000:d=2"
    );
    let mut p = project(f);
    write_bf20_voice(f, &source);
    p.tracks[0].items = vec![
        audio("left", 0, 800, 0, "voice"),
        audio("right", 800, 1100, 0, "prior"),
        audio("control", 1300, 1600, 1500, "voice"),
    ];
    p.save(&f.project).unwrap();
    p
}

fn decoder(f: &Fixture, case: &str) -> std::ffi::OsString {
    f.write("home/Library/Application Support/plastic/models/ggml-large-v3-turbo-q5_0.bin", case);
    f.write("bin/whisper-cli", &format!(r##"#!/bin/bash
set -euo pipefail
fixture={case}
for input in "$@"; do
  case "$input" in
    *-edge.wav)
      duration=$(ffprobe -v error -show_entries format=duration -of csv=p=0 "$input")
      length=$(awk -v d="$duration" 'BEGIN {{ printf "%d", int(d*100+0.5) }}')
      if [[ "$fixture" == tail ]]; then
        next='{{"text":"next","offsets":{{"from":300,"to":600}}}}'
        case "$length" in
          109) words="$next" ;;
          110) words='{{"text":"poll","offsets":{{"from":410,"to":700}}}}' ;;
          121) words="$next,"'{{"text":"poll","offsets":{{"from":790,"to":910}}}}' ;;
          *) words='' ;;
        esac
        printf '{{"result":{{"language":"en"}},"transcription":[%s]}}\n' "$words" > "$input.json"
        continue
      fi
      if [[ "$fixture" == breath ]]; then
        words=''
        if (( length >= 160 )); then
          words='{{"text":"traffic","offsets":{{"from":900,"to":1240}}}}'
        fi
        printf '{{"result":{{"language":"en"}},"transcription":[%s]}}\n' "$words" > "$input.json"
        continue
      fi
      if [[ "$fixture" == gap ]]; then
        case "$length" in
          110) words='{{"text":"discarded","offsets":{{"from":410,"to":700}}}}' ;;
          120) words='{{"text":"retained","offsets":{{"from":490,"to":720}}}}' ;;
          140) words='{{"text":"retained","offsets":{{"from":320,"to":540}}}}' ;;
          199) words='{{"text":"discarded","offsets":{{"from":600,"to":875}}}},{{"text":"retained","offsets":{{"from":905,"to":1125}}}}' ;;
          *) words='' ;;
        esac
        printf '{{"result":{{"language":"en"}},"transcription":[%s]}}\n' "$words" > "$input.json"
        continue
      fi
      case "$length" in
        110)
          prior=then
          if [[ "$fixture" == trim || "$fixture" == masked ]]; then prior=poll; fi
          words='{{"text":"'"$prior"'","offsets":{{"from":410,"to":700}}}}' ;;
        120) words='{{"text":"next","offsets":{{"from":490,"to":720}}}}' ;;
        141)
          head=poll
          if [[ "$fixture" == restore ]]; then head=oll; fi
          words='{{"text":"'"$head"'","offsets":{{"from":300,"to":500}}}},{{"text":"next","offsets":{{"from":700,"to":920}}}}'
          if [[ "$fixture" == masked ]]; then words='{{"text":"next","offsets":{{"from":700,"to":920}}}}'; fi ;;
        169) words='{{"text":"poll","offsets":{{"from":310,"to":780}}}},{{"text":"next","offsets":{{"from":980,"to":1210}}}}' ;;
        *) words='' ;;
      esac ;;
    *.wav) words='' ;;
    *) continue ;;
  esac
  printf '{{"result":{{"language":"en"}},"transcription":[%s]}}\n' "$words" > "$input.json"
done
"##));
    fs::set_permissions(f.path("bin/whisper-cli"), fs::Permissions::from_mode(0o700)).unwrap();
    std::env::join_paths(std::iter::once(f.path("bin")).chain(
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()),
    )).unwrap()
}

fn run(f: &Fixture, args: &[&str], path: Option<std::ffi::OsString>) -> Value {
    let mut command = f.command();
    if let Some(bin) = std::env::var_os("PLASTIC_BF15_BASELINE") {
        command = Command::new(bin);
        command.current_dir(&f.dir.0).env("HOME", f.path("home"))
            .env("TMPDIR", &f.dir.0).env("PLASTIC_HOME", support::repo())
            .env("PLASTIC_LIBRARY", f.path("library"));
    }
    if let Some(path) = path { command.env("PATH", path); }
    let args = args.iter().map(|arg| f.expand(arg)).collect::<Vec<_>>();
    support::parse_json(&passed(command.args(["--json".to_owned()]).args(args).arg(&f.project).output().unwrap()))
}

#[test]
fn bf15_flags_mid_in_and_keeps_a_contextually_clean_word() {
    let f = Fixture::new();
    let before = project(&f);
    let path = decoder(&f, "keep");
    let report = run(&f, &["verify", "--no-retakes", "--fix-joins"], Some(path));
    let right = report["joins"].as_array().unwrap().iter().find(|edge| edge["item"] == "right" && edge["side"] == "in").unwrap();
    assert_eq!(right["message"], "mid-speech in-point (IN_MID)", "{report}");
    assert_eq!(right["mid_cut_repair"]["action"], "keep", "{report}");
    assert!(right["kept_reason"].as_str().unwrap().contains("did not confirm"), "{report}");
    assert_eq!(Project::load(&f.project).unwrap(), before);
}

#[test]
fn bf15_repair_trims_a_repeated_head_and_reports_the_exact_ripple() {
    let f = Fixture::new();
    let original = Project::load(&f.project).unwrap();
    let mut before = project(&f);
    let mut picture = original.tracks.iter().find(|t| t.items.iter().any(|i| matches!(i.content, Content::Video { .. }))).unwrap().clone();
    let mut roll = picture.items.iter().find(|i| matches!(i.content, Content::Video { .. })).unwrap().clone();
    roll.id = "b-roll".into(); roll.start = ms(900); roll.end = ms(1250);
    if let Content::Video { audio, .. } = &mut roll.content { *audio = None; }
    picture.id = "b-roll-track".into();
    picture.items = vec![roll.clone()];
    before.media.insert("gfx".into(), Media {
        name: "Graphic".into(), path: Default::default(), kind: MediaKind::Code {
            source: fs::read_to_string(f.path("graphic.tsx")).unwrap(), width: before.canvas.width,
            height: before.canvas.height, assets: Default::default(),
        },
    });
    let graphic = Item {
        id: "graphic".into(), name: "Graphic".into(), start: ms(250), end: ms(1200),
        content: Content::Code { media: "gfx".into(), src_in: Time::ZERO, look: Default::default() },
        ..roll.clone()
    };
    let caption = Item {
        id: "caption".into(), name: "Caption".into(), start: ms(860), end: ms(1280),
        content: Content::Caption { text: "Next".into(), words: vec![Word { text: "Next".into(), start: ms(100), end: ms(300) }],
            style: CaptionStyle { preset: "classic".into(), position: None, transform: None, opacity: 1.0,
                segments: Vec::new(), highlight: "#ffffff".into(), overrides: Default::default() } },
        ..roll.clone()
    };
    before.tracks.extend([picture.clone(),
        plastic_core::model::Track { id: "graphics".into(), items: vec![graphic], ..picture.clone() },
        plastic_core::model::Track { id: "captions".into(), kind: TrackKind::Caption, items: vec![caption.clone()], ..picture },
    ]);
    before.save(&f.project).unwrap();
    let path = decoder(&f, "trim");
    run(&f, &["verify", "--no-retakes", "--fix-joins", "--from-time", "0.501", "--to-time", "0.7"], Some(path.clone()));
    assert_eq!(Project::load(&f.project).unwrap(), before, "the range excludes the join");
    let report = run(&f, &["verify", "--no-retakes", "--fix-joins", "--from-time", "0.5", "--to-time", "0.501"], Some(path));
    let fix = report["fixed_joins"].as_array().unwrap().iter().find(|entry| entry["item"] == "right").unwrap();
    assert_eq!(fix["mid_cut_action"], "trim_head", "{report}");
    assert_eq!(fix["source_from"], 0.59, "{report}");
    assert_eq!(fix["source_to"], 0.8, "{report}");
    assert_eq!(fix["ripple_seconds"], -0.21, "{report}");
    assert_eq!(report["ripple_seconds"], -0.21, "{report}");
    let saved = Project::load(&f.project).unwrap();
    assert_eq!(saved.duration(), before.duration() - ms(210));
    assert_eq!(saved.tracks[0].items.iter().find(|item| item.id == "right").unwrap().start, ms(500));
    let shift = |mut item: Item| { item.start = item.start - ms(210); item.end = item.end - ms(210); item };
    assert_eq!(saved.tracks[1].items, [shift(roll)]);
    assert_eq!(saved.tracks[3].items, [shift(caption)]);
    let fragments = &saved.tracks[2].items;
    assert_eq!(fragments.iter().map(|item| {
        let Content::Code { src_in, .. } = item.content else { panic!("lost code graphic") };
        (item.start, item.end, src_in)
    }).collect::<Vec<_>>(), [(ms(250), ms(500), Time::ZERO), (ms(500), ms(990), ms(460))]);
    run(&f, &["undo"], None);
    assert_eq!(Project::load(&f.project).unwrap(), before, "undo restores the complete pre-repair timeline");
}

#[test]
fn bf15_restore_clipped_first_word_when_context_confirms_it() {
    let f = Fixture::new();
    let before = project_with_floor(&f, 0.0);
    let path = decoder(&f, "restore");
    let report = run(&f, &["verify", "--no-retakes", "--fix-joins"], Some(path));
    let saved = Project::load(&f.project).unwrap();
    assert_eq!(saved.tracks[0].items[1].content.sound().unwrap().1, ms(310));
    let fixed = report["fixed_joins"].as_array().unwrap().iter().find(|edge| edge["item"] == "right").unwrap();
    assert_eq!(fixed["mid_cut_action"], "restore_head", "{report}");
    assert_eq!(fixed["source_from"], 0.31, "{report}");
    assert_eq!(fixed["source_to"], 0.59, "{report}");
    assert_eq!(report["ripple_seconds"], 0.28, "{report}");
    assert_eq!(saved.duration(), before.duration() + ms(280));
}

#[test]
fn bf15_trims_a_repeat_even_when_whisper_drops_the_fragment_in_context() {
    let f = Fixture::new();
    project(&f);
    let path = decoder(&f, "masked");
    let report = run(&f, &["verify", "--no-retakes", "--fix-joins"], Some(path));
    let fixed = report["fixed_joins"].as_array().unwrap().iter().find(|edge| edge["item"] == "right").unwrap();
    assert_eq!(fixed["mid_cut_action"], "trim_head", "{report}");
    assert_eq!(fixed["source_to"], 0.8, "{report}");
}

#[test]
fn bf15_trims_a_last_word_fragment_repeated_in_the_following_clip() {
    let f = Fixture::new();
    let mut p = project(&f);
    p.tracks[0].items = vec![audio("left", 0, 610, 500, "voice"), audio("right", 610, 1110, 0, "prior")];
    p.save(&f.project).unwrap();
    let path = decoder(&f, "tail");
    let report = run(&f, &["verify", "--no-retakes", "--fix-joins", "--from-time", "0.61", "--to-time", "0.611"], Some(path));
    let saved = Project::load(&f.project).unwrap();
    assert_eq!(saved.tracks[0].items[0].end, ms(490), "{report}");
    assert_eq!(saved.tracks[0].items[1].start, ms(490));
    let fixed = report["fixed_joins"].as_array().unwrap().iter().find(|edge| edge["item"] == "left").unwrap();
    assert_eq!(fixed["mid_cut_action"], "trim_tail", "{report}");
    assert_eq!(fixed["ripple_seconds"], -0.12, "{report}");
}

#[test]
fn bf20_does_not_flag_room_tone_as_mid_speech() {
    let f = Fixture::new();
    bf20_room_tone_project(&f);

    let control = run(&f, &["verify", "--no-retakes", "--from-time", "1.3", "--to-time", "1.301"], None);
    assert!(control["joins"].as_array().unwrap().iter().any(|join| {
        join["item"] == "control" && join["side"] == "in"
    }), "the neighboring -39 dB speech control should remain detectable: {control}");

    let quiet = run(&f, &["verify", "--no-retakes", "--from-time", "0.8", "--to-time", "0.801"], None);
    assert!(!quiet["joins"].as_array().unwrap().iter().any(|join| {
        join["item"] == "left" && join["side"] == "out"
    }), "the -55 dB room-tone out-point should not be reported: {quiet}");
}

#[test]
fn bf20_still_repairs_speech_on_a_quiet_recording() {
    let f = Fixture::new();
    let floor = std::f64::consts::SQRT_2 * 10_f64.powf(-75.0 / 20.0);
    let voice = std::f64::consts::SQRT_2 * 10_f64.powf(-50.0 / 20.0);
    let mut p = project(&f);
    write_bf20_voice(&f, &format!(
        "aevalsrc={floor}*sin(2*PI*1300*t)+{voice}*sin(2*PI*440*t)*between(t\\,0.4\\,1.4):s=48000:d=2"
    ));
    p.tracks[0].items = vec![audio("left", 0, 800, 0, "voice")];
    p.save(&f.project).unwrap();
    let report = run(&f, &["verify", "--no-retakes", "--from-time", "0.8", "--to-time", "0.801"], None);
    assert_eq!(report["joins"][0]["side"], "out", "{report}");
    let to = report["joins"][0]["fix"]["source_time"].as_f64().unwrap_or_else(|| panic!("{report}"));
    assert!((1.39..1.41).contains(&to), "{report}");
}

#[test]
fn bf20_does_not_extend_a_completed_word_through_breath_noise() {
    let f = Fixture::new();
    let floor = std::f64::consts::SQRT_2 * 10_f64.powf(-75.0 / 20.0);
    let speech = std::f64::consts::SQRT_2 * 10_f64.powf(-39.0 / 20.0);
    let breath = std::f64::consts::SQRT_2 * 10_f64.powf(-45.0 / 20.0);
    let mut p = project(&f);
    let source = format!(
        "aevalsrc={floor}*sin(2*PI*1300*t)+({speech}*sin(2*PI*440*t))*between(t\\,0.60\\,0.94)+({breath}*sin(2*PI*2300*t))*(between(t\\,0.94\\,0.98)+between(t\\,1.02\\,1.19)):s=48000:d=2"
    );
    write_bf20_voice(&f, &source);
    p.tracks[0].items = vec![audio("left", 0, 1000, 0, "voice"), audio("right", 1000, 1300, 0, "prior")];
    p.save(&f.project).unwrap();
    let path = decoder(&f, "breath");

    let report = run(&f, &["verify", "--from-time", "1.0", "--to-time", "1.001"], Some(path.clone()));
    let edge = report["joins"].as_array().unwrap().iter()
        .find(|join| join["item"] == "left" && join["side"] == "out");
    let edge = edge.unwrap_or_else(|| panic!("expected the breath-noise out-point report: {report}"));
    assert!(edge["fix"].is_null() && edge["kept_reason"] == "breath/noise after the last word",
        "completed last word must not be extended through the later breath: {report}");
    let repaired = run(&f, &["verify", "--fix-joins", "--from-time", "1.0", "--to-time", "1.001"], Some(path));
    assert!(!repaired["fixed_joins"].as_array().unwrap().iter().any(|join| join["item"] == "left"),
        "--fix-joins must leave the out-point unchanged: {repaired}");
    assert_eq!(Project::load(&f.project).unwrap().tracks[0].items[0].end, ms(1000));

    p.tracks[0].items[1] = audio("right", 1000, 1300, 1100, "voice");
    p.save(&f.project).unwrap();
    let repaired = run(&f, &["verify", "--fix-joins", "--allow-heal", "--from-time", "1.0", "--to-time", "1.001"], None);
    assert_eq!(repaired["fixed_joins"], serde_json::json!([]), "{repaired}");
    assert_eq!(repaired["healed_joins"], serde_json::json!([]), "{repaired}");
    assert_eq!(repaired["faded_joins"], serde_json::json!([]), "{repaired}");
    assert_eq!(Project::load(&f.project).unwrap(), p);
}

#[test]
fn bf20_keeps_an_in_point_between_completed_neighboring_words() {
    let f = Fixture::new();
    let floor = std::f64::consts::SQRT_2 * 10_f64.powf(-75.0 / 20.0);
    let voice = std::f64::consts::SQRT_2 * 10_f64.powf(-35.0 / 20.0);
    let valley = std::f64::consts::SQRT_2 * 10_f64.powf(-48.0 / 20.0);
    let mut p = project(&f);
    let source = format!(
        "aevalsrc={floor}*sin(2*PI*1300*t)+({voice}*sin(2*PI*440*t))*between(t\\,0.30\\,0.575)+({valley}*sin(2*PI*1700*t))*between(t\\,0.575\\,0.605)+({voice}*sin(2*PI*700*t))*between(t\\,0.605\\,1.20):s=48000:d=2"
    );
    write_bf20_voice(&f, &source);
    p.tracks[0].items = vec![audio("left", 0, 500, 0, "prior"), audio("right", 500, 1300, 590, "voice")];
    p.save(&f.project).unwrap();
    let path = decoder(&f, "gap");

    let report = run(&f, &["verify", "--from-time", "0.5", "--to-time", "0.501"], Some(path.clone()));
    let edge = report["joins"].as_array().unwrap().iter()
        .find(|join| join["item"] == "right" && join["side"] == "in")
        .unwrap_or_else(|| panic!("expected the acoustic edge for the neighboring-word control: {report}"));
    assert_eq!(edge["fix"], Value::Null, "{report}");
    assert_eq!(edge["kept_reason"], "the in-point sits in the gap between a discarded word and this clip's first word", "{report}");
    assert!(!report["fixed_joins"].as_array().unwrap().iter().any(|join| join["item"] == "right"), "{report}");
    assert_eq!(Project::load(&f.project).unwrap().tracks[0].items[1].content.sound().unwrap().1, ms(590));
    let repaired = run(&f, &["verify", "--fix-joins", "--from-time", "0.5", "--to-time", "0.501"], Some(path));
    assert!(!repaired["fixed_joins"].as_array().unwrap().iter().any(|join| join["item"] == "right"), "{repaired}");

    let blank = decoder(&f, "empty");
    let undecoded = run(&f, &["verify", "--from-time", "0.5", "--to-time", "0.501"], Some(blank));
    assert_eq!(undecoded["joins"][0]["kept_reason"], "the in-point sits in a quiet gap between discarded audio and this clip's speech", "{undecoded}");
}

#[path = "../../../parity/contracts/support.rs"]
mod support;

use plastic_core::model::{Content, Gain, Item, Media, MediaKind, Project, TrackKind};
use plastic_core::time::Time;
use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::Command;
use support::{Fixture, parse_json, passed, run};

fn command(f: &Fixture) -> Command {
    let current = f.command();
    let Some(bin) = std::env::var_os("PLASTIC_BF11_TEST_BIN") else { return current };
    let mut old = Command::new(bin);
    old.current_dir(&f.dir.0);
    for (key, value) in current.get_envs() {
        if let Some(value) = value { old.env(key, value); } else { old.env_remove(key); }
    }
    old
}

fn cli(f: &Fixture, args: &[&str]) -> Value {
    parse_json(&passed(run(command(f).arg("--json").args(args.iter().map(|arg| f.expand(arg))), None)))
}

fn recognizer(f: &Fixture, script: &str) -> std::ffi::OsString {
    f.write("home/Library/Application Support/plastic/models/ggml-large-v3-turbo-q5_0.bin", "model");
    f.write("bin/whisper-cli", script);
    fs::set_permissions(f.path("bin/whisper-cli"), fs::Permissions::from_mode(0o700)).unwrap();
    std::env::join_paths(std::iter::once(f.path("bin")).chain(
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()),
    )).unwrap()
}

fn mcp(f: &Fixture, name: &str, args: Value) -> Value {
    let request = json!({"jsonrpc":"2.0","id":1,"method":"tools/call",
        "params":{"name":name,"arguments":args}});
    let output = passed(run(command(f).arg("mcp"), Some(&format!("{request}\n"))));
    let reply = parse_json(output.lines().find(|s| s.trim_start().starts_with('{')).unwrap());
    assert_eq!(reply["result"]["isError"], false, "{reply}");
    reply["result"]["content"].clone()
}

fn voice(f: &Fixture, tail_db: i32) -> Project {
    let wav = f.path("voice.wav");
    let amp = |db| std::f64::consts::SQRT_2 * 10_f64.powf(f64::from(db) / 20.0);
    let signal = format!(r"aevalsrc={}*sin(2*PI*1200*t)+sin(2*PI*440*t)*({}*between(t\,0.10\,0.50)+{}*between(t\,0.50\,0.90)):s=48000:d=3",
        amp(-70), amp(-20), amp(tail_db));
    passed(Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-f", "lavfi", "-i", &signal,
        "-c:a", "pcm_f32le"]).arg(&wav).output().unwrap());
    let mut p = Project::load(&f.project).unwrap();
    p.tracks.truncate(1);
    p.tracks[0].kind = TrackKind::Audio;
    p.tracks[0].items = vec![Item {
        id: "cut".into(), name: "cut".into(), start: Time::ZERO, end: Time::from_millis(600),
        content: Content::Audio { media: "voice".into(), src_in: Time::ZERO, gain: Gain::UNITY, speed: Default::default() },
        hidden: false, z_index: 0.0, unsupported: Default::default(),
    }];
    p.media.insert("voice".into(), Media {
        name: "Voice".into(), path: wav, kind: MediaKind::Audio { duration: Time::from_millis(3000) },
    });
    p.save(&f.project).unwrap();
    p
}

fn first_out(report: &Value) -> &Value {
    report["joins"].as_array().unwrap().iter().find(|edge| edge["item"] == "cut" && edge["side"] == "out")
        .unwrap_or_else(|| panic!("missing cut-out in {report}"))
}

#[test]
fn bf11_ignores_a_decay_close_to_the_floor() {
    let f = Fixture::new();
    let expected = voice(&f, -53);
    let report = cli(&f, &["verify", "$project", "--no-retakes", "--fix-joins"]);
    assert_eq!(report["joins"], json!([]), "{report}");
    assert_eq!(report["fixed_joins"], json!([]), "{report}");
    assert_eq!(Project::load(&f.project).unwrap(), expected);
}

#[test]
fn bf11_limits_the_restoration_to_the_next_word_start() {
    let f = Fixture::new();
    voice(&f, -22);
    f.write("library/demo.plastic/transcript.json", r#"[
        {"text":"ends","media":"voice","start":0.1,"end":0.70,"src":[0.1,0.70]},
        {"text":"another","media":"voice","start":0.75,"end":0.89,"src":[0.75,0.89]}
    ]"#);
    let report = cli(&f, &["verify", "$project", "--no-retakes"]);
    let proposed = first_out(&report)["fix"]["source_time"].as_f64().unwrap();
    assert!((proposed - 0.75).abs() < 1e-8, "{report}");
    let result = cli(&f, &["verify", "$project", "--no-retakes", "--fix-joins"]);
    assert_eq!(result["fixed_joins"][0]["source_time"], 0.75, "{result}");
    assert_eq!(Project::load(&f.project).unwrap().duration(), Time::from_millis(750));
}

#[test]
fn bf11_does_not_restore_a_repeat_of_words_in_the_same_clip() {
    let f = Fixture::new();
    let original = voice(&f, -22);
    f.write("library/demo.plastic/transcript.json", r#"[
        {"text":"fills","media":"voice","start":0.1,"end":0.28,"src":[0.1,0.28]},
        {"text":"fills","media":"voice","start":0.51,"end":0.88,"src":[0.51,0.88]}
    ]"#);
    let report = cli(&f, &["verify", "$project", "--no-retakes", "--fix-joins"]);
    let warning = first_out(&report);
    assert!(warning["fix"].is_null(), "{warning}");
    assert!(warning["kept_reason"].as_str().unwrap().contains("repeat words from the same clip"), "{warning}");
    assert_eq!(report["fixed_joins"], json!([]), "{report}");
    assert_eq!(Project::load(&f.project).unwrap().duration(), original.duration());
}

#[test]
fn bf11_does_not_restore_loud_audio_that_leaves_the_edge_word_intact() {
    let f = Fixture::new();
    let p = voice(&f, -22);
    f.write("library/demo.plastic/transcript.json", r#"[
        {"text":"intact","media":"voice","start":0.1,"end":0.67,"src":[0.1,0.67]}
    ]"#);
    let path = recognizer(&f, r#"#!/bin/bash
set -euo pipefail
touch decoder-ran
for input in "$@"; do
    case "$input" in
        *.wav)
            printf '%s\n' '{"result":{"language":"en"},"transcription":[{"text":"intact","offsets":{"from":100,"to":580}}]}' > "$input.json"
            ;;
    esac
done
"#);
    let quick = parse_json(&passed(run(command(&f).env("PATH", &path)
        .args(["verify", "--json", "--no-retakes"]).arg(&f.project), None)));
    assert!(first_out(&quick)["fix"].is_null(), "{quick}");
    assert!(!f.path("decoder-ran").exists(), "quick verification called Whisper");
    let report = parse_json(&passed(run(command(&f).env("PATH", path)
        .args(["verify", "--json", "--fix-joins", "--no-retakes"]).arg(&f.project), None)));
    assert_eq!(report["fixed_joins"], json!([]), "{report}");
    assert_eq!(report["faded_joins"], json!([]), "{report}");
    assert!(first_out(&report)["kept_reason"].as_str().unwrap().contains("transcript did not change"), "{report}");
    assert_eq!(Project::load(&f.project).unwrap(), p);
}

fn picture(f: &Fixture, times: &[(&str, i64, i64)]) -> Project {
    let mut p = Project::load(&f.project).unwrap();
    p.canvas.fps = 30;
    p.tracks.retain(|track| track.items.iter().any(|item| matches!(item.content, Content::Video { .. })));
    let template = p.tracks[0].items[0].clone();
    p.tracks[0].items = times.iter().map(|&(id, start, end)| {
        let mut item = template.clone();
        item.id = id.into();
        item.start = Time::from_millis(start);
        item.end = Time::from_millis(end);
        let Content::Video { src_in, audio, .. } = &mut item.content else { panic!("expected video fixture") };
        *src_in = item.start;
        *audio = None;
        item
    }).collect();
    p.save(&f.project).unwrap();
    p
}

fn findings<'a>(report: &'a Value, prefix: &str) -> Vec<&'a Value> {
    report["findings"].as_array().unwrap().iter().filter(|f| f["message"].as_str().unwrap().starts_with(prefix)).collect()
}

#[test]
fn bf11_checks_the_delivery_grid_and_scopes_frame_gap_findings() {
    let f = Fixture::new();
    picture(&f, &[("left", 0, 1014), ("right", 1021, 2000)]);
    let ordinary = cli(&f, &["verify", "$project", "--no-retakes"]);
    let gaps = findings(&ordinary, "track gap");
    assert_eq!(gaps.len(), 1, "{ordinary}");
    assert!(gaps[0]["message"].as_str().unwrap().contains("1.016666667s (60 fps)"), "{gaps:?}");
    let outside = cli(&f, &["verify", "$project", "--no-retakes", "--from-time", "1.018", "--to-time", "1.025"]);
    assert!(findings(&outside, "track gap").is_empty(), "{outside}");
    let only_30 = cli(&f, &["verify", "$project", "--no-retakes", "--fps", "30"]);
    assert!(findings(&only_30, "track gap").is_empty(), "{only_30}");

    picture(&f, &[("left", 0, 1023), ("right", 1028, 2000)]);
    let output = mcp(&f, "verify_timeline", json!({"project":f.project,"export_fps":120,"no_retakes":true}));
    let result = parse_json(output[0]["text"].as_str().unwrap());
    let gaps = findings(&result, "track gap");
    assert_eq!(gaps.len(), 1, "{result}");
    assert!(gaps[0]["message"].as_str().unwrap().contains("1.025000000s (120 fps)"), "{gaps:?}");
    let fixed = cli(&f, &["verify", "$project", "--fix-joins", "--no-retakes", "--fps", "120"]);
    assert_eq!(fixed["fixed_joins"][0]["item"], "left", "{fixed}");
    assert!(findings(&fixed, "track gap").is_empty(), "{fixed}");
}

#[test]
fn bf11_scopes_gap_findings_by_the_gap_not_the_clip() {
    let f = Fixture::new();
    picture(&f, &[("left", 0, 995), ("right", 1004, 2000)]);
    let report = cli(&f, &["verify", "$project", "--no-retakes", "--from-time", "0.5", "--to-time", "0.99"]);
    assert!(findings(&report, "track gap").is_empty(), "{report}");
    let report = cli(&f, &["verify", "$project", "--no-retakes", "--from-time", "0.99", "--to-time", "1.002"]);
    assert_eq!(findings(&report, "track gap")[0]["item"], "left", "{report}");
}

#[test]
fn bf11_scopes_a_source_overrun_to_the_uncovered_end() {
    let f = Fixture::new();
    let mut p = picture(&f, &[("overrun", 0, 2000)]);
    let media = p.tracks[0].items[0].content.media().unwrap();
    let MediaKind::Video { duration, .. } = &mut p.media.get_mut(media).unwrap().kind else {
        panic!("expected video");
    };
    *duration = Time::from_millis(1000);
    p.save(&f.project).unwrap();

    let early = cli(&f, &["verify", "$project", "--no-retakes", "--to-time", "1"]);
    assert!(findings(&early, "item overrun reads").is_empty(), "{early}");
    let late = run(command(&f).args(["--json", "verify", "--no-retakes", "--from-time", "1.5"]).arg(&f.project), None);
    assert_eq!(late.status.code(), Some(1), "{}", String::from_utf8_lossy(&late.stderr));
    let late = parse_json(&String::from_utf8_lossy(&late.stdout));
    assert_eq!(findings(&late, "item overrun reads").len(), 1, "{late}");
}

#[test]
fn bf11_reports_an_audio_dropout_between_video_frames() {
    let f = Fixture::new();
    let mut p = voice(&f, -53);
    let first = &mut p.tracks[0].items[0];
    first.end = Time::from_millis(990);
    let mut second = first.clone();
    second.id = "next".into();
    second.start = Time::from_millis(994);
    second.end = Time::from_millis(1400);
    p.tracks[0].items.push(second);
    p.save(&f.project).unwrap();
    let report = cli(&f, &["verify", "$project", "--no-retakes"]);
    let gaps = findings(&report, "track gap");
    assert_eq!(gaps.len(), 1, "{report}");
    assert!(gaps[0]["message"].as_str().unwrap().contains("interrupts audio between video frames"), "{report}");
}

#[test]
fn bf11_black_checks_the_composite_even_without_layout_controls() {
    let f = Fixture::new();
    let mut p = picture(&f, &[("camera", 0, 2000)]);
    let mut graphics = p.tracks[0].clone();
    graphics.id = "Graphics".into();
    graphics.name = "Graphics".into();
    graphics.items[0].id = "graphic".into();
    graphics.items[0].end = Time::from_millis(500);
    p.tracks.push(graphics);
    p.save(&f.project).unwrap();
    let covered = cli(&f, &["verify", "$project", "--no-retakes"]);
    assert!(findings(&covered, "black from").is_empty(), "{covered}");

    p.tracks[0].visible = false;
    // The audio/text timeline continues after the graphic ends.
    p.tracks[0].items[0].hidden = true;
    let tail = Item {
        id: "return".into(), start: Time::from_millis(1800), end: Time::from_millis(2000),
        ..p.tracks[1].items[0].clone()
    };
    p.tracks[1].items.push(tail);
    p.save(&f.project).unwrap();
    let black = cli(&f, &["verify", "$project", "--no-retakes", "--from-time", "1", "--to-time", "1.05"]);
    assert_eq!(findings(&black, "black from").len(), 1, "{black}");
    let early = cli(&f, &["verify", "$project", "--no-retakes", "--to-time", "0.4"]);
    assert!(findings(&early, "black from").is_empty(), "{early}");
}

#[test]
fn bf11_grab_frame_agrees_with_adjacent_preview_samples() {
    let f = Fixture::new();
    passed(Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-f", "lavfi", "-i",
        "color=blue:s=32x32:r=25:d=0.2,drawbox=color=red:t=fill:enable='eq(n,0)'",
        "-c:v", "libx264", "-g", "1"]).arg(f.path("adjacent.mp4")).output().unwrap());
    cli(&f, &["media", "add", "$project", "adjacent.mp4", "--id", "adjacent"]);
    let grab = |at| mcp(&f, "grab_frame", json!({"project":f.project,"media":"adjacent","at":at}));
    let a = grab(1.0 / 60.0);
    let b = grab(2.0 / 60.0);
    assert_ne!(a[1]["data"], b[1]["data"], "adjacent requests both returned the later 25 fps source frame");
    assert_eq!(a[1]["data"], grab(0.0)[1]["data"]);
    assert_eq!(b[1]["data"], grab(0.04)[1]["data"]);
    assert_eq!(parse_json(a[0]["text"].as_str().unwrap())["at"], 0.0);
    assert_eq!(parse_json(b[0]["text"].as_str().unwrap())["at"], 0.04);
    assert!(fs::metadata(f.path("adjacent.mp4")).unwrap().len() > 0);
}

fn fragment_project(f: &Fixture, contiguous: bool, rising: bool) {
    let mut p = Project::load(&f.project).unwrap();
    p.tracks.truncate(2);
    let make = |id: &str, media: &str, start, end, src_in| Item {
        id: id.into(), name: id.into(), start: Time::from_millis(start), end: Time::from_millis(end),
        content: Content::Audio { media: media.into(), src_in: Time::from_millis(src_in), gain: Gain::UNITY, speed: Default::default() },
        hidden: false, z_index: 0.0, unsupported: Default::default(),
    };
    p.tracks[0].kind = TrackKind::Audio;
    p.tracks[0].items = vec![make("syllable", "voice", 1500, 1760, 1200)];
    if contiguous {
        p.tracks[0].items.push(make("same-take", "voice", 900, 1500, 600));
    }
    p.tracks[1].kind = TrackKind::Audio;
    p.tracks[1].items = vec![make("context", "context", 0, 3260, 0)];
    let onset = if rising { r"(1+0.8*gte(t\,1.20))" } else { "1" };
    let voice = format!(r"440*t)*({onset}*between(t\,1.00\,1.41)+between(t\,0.40\,0.65)+between(t\,2.30\,2.65))");
    for (id, tones) in [
        ("voice", voice.as_str()),
        ("context", r"300*t)*(between(t\,0.25\,0.95)+between(t\,2.05\,2.90))"),
    ] {
        let wav = f.path(&format!("{id}.wav"));
        let signal = format!("aevalsrc=0.0006*sin(2*PI*1200*t)+0.25*sin(2*PI*{tones}:s=48000:d=3.26");
        passed(Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-f", "lavfi", "-i", &signal,
            "-c:a", "pcm_f32le"]).arg(&wav).output().unwrap());
        p.media.insert(id.into(), Media {
            name: id.into(), path: wav, kind: MediaKind::Audio { duration: Time::from_millis(3260) },
        });
    }
    p.save(&f.project).unwrap();
}

fn fragment_verification(f: &Fixture, case: &str) -> Value {
    // This recognizer answers differently for the same sound, so no saved answer may stand in.
    let _ = fs::remove_dir_all(f.project.join(".plastic/transcripts"));
    let path = recognizer(f, r#"#!/bin/bash
set -euo pipefail
for input in "$@"; do
    case "$input" in
        *.wav)
            n=$(ffprobe -v error -select_streams a:0 -show_entries stream=duration_ts -of csv=p=0 "$input")
            case "$n" in
                47360) words='{"text":"separate","offsets":{"from":1000,"to":1580}}' ;;
                52160)
                    present=$(ffmpeg -nostdin -v error -ss 1.55 -i "$input" -t 0.06 -f s16le - | od -An -v -td2 | awk '{for(i=1;i<=NF;i++) if ($i > 2000 || $i < -2000) loud=1} END {print loud+0}')
                    case "$BF11_FRAGMENT:$present" in
                        drift:1) words='{"text":"yes","offsets":{"from":1470,"to":1600}}' ;;
                        drift:0) words='{"text":"yes","offsets":{"from":1490,"to":1620}}' ;;
                        stitch:1) words='{"text":"eight","offsets":{"from":1510,"to":1920}}' ;;
                        stitch:0) words='{"text":"eight","offsets":{"from":1700,"to":1960}}' ;;
                        masked:*) words='{"text":"them","offsets":{"from":1280,"to":1950}}' ;;
                        shared:1) words='{"text":"to","offsets":{"from":1250,"to":1490}},{"text":"readers","offsets":{"from":1490,"to":1880}},{"text":"builders","offsets":{"from":2090,"to":2510}}' ;;
                        shared:0) words='{"text":"readers","offsets":{"from":1610,"to":1950}}' ;;
                        whole:1) words='{"text":"like","offsets":{"from":1490,"to":1670}},{"text":"separate","offsets":{"from":1800,"to":2350}}' ;;
                        whole:0) words='{"text":"other","offsets":{"from":1500,"to":2100}},{"text":"later","offsets":{"from":2100,"to":2550}}' ;;
                        changed:1) words='{"text":"rate","offsets":{"from":1510,"to":1720}}' ;;
                        changed:0) words='' ;;
                        *) exit 1 ;;
                    esac
                    ;;
                *) echo "unexpected fixture input: $n" >&2; exit 1 ;;
            esac
            printf '{"result":{"language":"en"},"transcription":[%s]}\n' "$words" > "$input.json"
            ;;
    esac
done
"#);
    let output = run(command(f).env("PATH", path).env("BF11_FRAGMENT", case)
        .args(["verify", "--json"]).arg(&f.project), None);
    assert!(!String::from_utf8_lossy(&output.stderr).contains("could not check fragment"), "{output:?}");
    parse_json(&passed(output))
}

#[test]
fn bf11_does_not_flag_a_source_contiguous_split() {
    let f = Fixture::new();
    fragment_project(&f, true, false);
    let report = fragment_verification(&f, "changed");
    assert!(findings(&report, "fragment plays").is_empty(), "{report}");
    let mut p = Project::load(&f.project).unwrap();
    let neighbor = p.tracks[0].items.iter_mut().find(|item| item.id == "same-take").unwrap();
    let Content::Audio { src_in, .. } = &mut neighbor.content else { unreachable!() };
    *src_in = *src_in - Time(44_453);
    p.save(&f.project).unwrap();
    let report = fragment_verification(&f, "changed");
    assert!(findings(&report, "fragment plays").is_empty(), "{report}");
}

#[test]
fn bf11_does_not_flag_transcript_timing_drift_with_unchanged_edit_text() {
    let f = Fixture::new();
    fragment_project(&f, false, false);
    let report = fragment_verification(&f, "drift");
    assert!(findings(&report, "fragment plays").is_empty(), "{report}");
    let changed = fragment_verification(&f, "changed");
    assert_eq!(findings(&changed, "fragment plays")[0]["item"], "syllable", "{changed}");
}

#[test]
fn bf11_compares_words_without_counting_shifts_as_insertions() {
    let f = Fixture::new();
    fragment_project(&f, false, false);
    for case in ["shared", "whole"] {
        let report = fragment_verification(&f, case);
        assert!(findings(&report, "fragment plays").is_empty(), "{case}: {report}");
    }
}

#[test]
fn bf11_recognizes_a_stitch_when_the_decode_onset_shifts_near_the_far_edge() {
    let f = Fixture::new();
    fragment_project(&f, false, false);
    let report = fragment_verification(&f, "stitch");
    assert_eq!(findings(&report, "fragment plays").len(), 1, "{report}");
}

#[test]
fn bf11_keeps_a_masked_fragment_only_with_an_acoustic_cut_into_speech() {
    for rising in [false, true] {
        let f = Fixture::new();
        fragment_project(&f, false, rising);
        let report = fragment_verification(&f, "masked");
        assert_eq!(findings(&report, "fragment plays").len(), usize::from(rising), "{report}");
    }
}

#[test]
fn bf11_checks_cached_fragments_in_quick_mode_and_honors_scope() {
    let f = Fixture::new();
    fragment_project(&f, false, false);
    let no_cache = cli(&f, &["verify", "$project", "--no-retakes"]);
    assert!(findings(&no_cache, "fragment").is_empty(), "{no_cache}");
    f.write("library/demo.plastic/transcript.json", r#"[
        {"text":"separate","media":"voice","start":1.4,"end":1.8,"src":[1.0,1.51]}
    ]"#);
    let near = cli(&f, &["verify", "$project", "--no-retakes", "--from-time", "1.45", "--to-time", "1.8"]);
    let candidates = findings(&near, "fragment candidate");
    assert_eq!(candidates.len(), 1, "{near}");
    assert_eq!(candidates[0]["item"], "syllable", "{near}");
    assert!(candidates[0]["fix"].as_str().unwrap().contains("confirm before editing"), "{near}");
    assert!(findings(&near, "fragment plays").is_empty(), "{near}");
    let outside = cli(&f, &["verify", "$project", "--no-retakes", "--from-time", "2", "--to-time", "2.3"]);
    assert!(findings(&outside, "fragment").is_empty(), "{outside}");
}

#[test]
fn bf11_app_chat_returns_retryable_status_then_waits_for_readiness() {
    use std::sync::{Arc, atomic::{AtomicBool, Ordering}};
    use std::time::Duration;

    struct Mailbox(Arc<AtomicBool>, Option<std::thread::JoinHandle<usize>>);
    impl Drop for Mailbox {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Release);
            if let Some(worker) = self.1.take() {
                let result = worker.join();
                if !std::thread::panicking() { result.unwrap(); }
            }
        }
    }

    let f = Fixture::new();
    let state = f.project.join(".plastic");
    fs::create_dir_all(&state).unwrap();
    let app = json!({"project": f.project, "pid": std::process::id(), "chat_session": "bf11-fixture"});
    fs::write(state.join("app.json"), app.to_string()).unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let worker = {
        let stop = Arc::clone(&stop);
        std::thread::spawn(move || {
            let mut last = None;
            let mut waiting = 0;
            let mut sent = 0;
            while !stop.load(Ordering::Acquire) {
                if let Ok(bytes) = fs::read(state.join("command.json"))
                    && let Ok(command) = serde_json::from_slice::<Value>(&bytes)
                    && let Some(id) = command["id"].as_u64()
                    && last != Some(id)
                {
                    assert_eq!(command["chat_session"], "bf11-fixture");
                    let is_waiting = command["prompt"] == "Send when ready";
                    waiting += usize::from(is_waiting);
                    let report = if is_waiting && waiting == 2 {
                        sent += 1;
                        json!({"turn_id":id.to_string(),"status":"done","reply":"Ready"})
                    } else {
                        json!({"turn_id":id.to_string(),"status":"retryable","code":"models_loading","error":"Chat models are loading. Retry shortly."})
                    };
                    let receipt = state.join(command["receipt"].as_str().unwrap()).join("result.json");
                    fs::write(receipt, report.to_string()).unwrap();
                    let mut ack = app.clone();
                    ack["last_command"] = json!(id);
                    let staged = state.join("next-state.json");
                    fs::write(&staged, ack.to_string()).unwrap();
                    fs::rename(staged, state.join("app.json")).unwrap();
                    last = Some(id);
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            sent
        })
    };
    let mut mailbox = Mailbox(stop, Some(worker));
    let retry = cli(&f, &["app", "chat", "$project", "Do not send", "--timeout", "3"]);
    assert_eq!(retry["status"], "retryable", "{retry}");
    assert_eq!(retry["code"], "models_loading", "{retry}");
    let done = cli(&f, &["app", "chat", "$project", "Send when ready", "--wait", "--timeout", "3"]);
    assert_eq!(done["status"], "done", "{done}");
    assert_eq!(done["reply"], "Ready", "{done}");
    mailbox.0.store(true, Ordering::Release);
    assert_eq!(mailbox.1.take().unwrap().join().unwrap(), 1);
}

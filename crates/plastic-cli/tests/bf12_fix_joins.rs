#[path = "../../../parity/contracts/support.rs"]
mod support;

use plastic_core::model::{CaptionSegment, CaptionStyle, Content, Gain, Item, Media, MediaKind, Project, Track, TrackKind, Word};
use plastic_core::time::Time;
use serde_json::Value;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::Command;
use support::{Fixture, parse_json, passed};

fn ms(value: i64) -> Time {
    Time::from_millis(value)
}

fn item(id: &str, start: i64, end: i64, content: Content) -> Item {
    Item {
        id: id.into(), name: id.into(), start: ms(start), end: ms(end), content,
        hidden: false, z_index: 0.0, unsupported: Default::default(),
    }
}

fn audio(id: &str, start: i64, end: i64, src_in: i64) -> Item {
    item(id, start, end, Content::Audio {
        media: "voice".into(), src_in: ms(src_in), gain: Gain::UNITY, speed: Default::default(),
    })
}

fn voice(f: &Fixture, items: Vec<Item>, quiet_attack: bool) -> Project {
    let wav = f.path("voice.wav");
    let amp = |db| std::f64::consts::SQRT_2 * 10_f64.powf(f64::from(db) / 20.0);
    let attack = if quiet_attack { amp(-64) } else { 0.0 };
    let signal = format!(r"aevalsrc={}*sin(2*PI*1200*t)+sin(2*PI*440*t)*({}*between(t\,0.30\,0.59999)+{}*between(t\,0.60\,0.89999)+{attack}*between(t\,1.4\,1.49999)+{}*between(t\,1.50\,2.09999)):s=48000:d=4",
        amp(-70), amp(-18), amp(-45), amp(-18));
    passed(Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-f", "lavfi", "-i", &signal,
        "-c:a", "pcm_f32le"]).arg(&wav).output().unwrap());
    let mut p = Project::load(&f.project).unwrap();
    p.tracks.truncate(1);
    p.tracks[0].kind = TrackKind::Audio;
    p.tracks[0].items = items;
    p.media.insert("voice".into(), Media {
        name: "Voice".into(), path: wav, kind: MediaKind::Audio { duration: ms(4000) },
    });
    p.save(&f.project).unwrap();
    p
}

fn find<'a>(p: &'a Project, id: &str) -> &'a Item {
    p.tracks.iter().flat_map(|track| &track.items).find(|item| item.id == id)
        .unwrap_or_else(|| panic!("missing {id}"))
}

fn picture(p: &Project) -> Track {
    let is_video = |item: &Item| matches!(item.content, Content::Video { .. });
    let mut track = p.tracks.iter().find(|track| track.items.iter().any(is_video))
        .expect("fixture has a video track").clone();
    track.items.retain(is_video);
    track
}

fn fix(f: &Fixture, extra: &[&str]) -> Value {
    let mut args = vec!["verify", "$project", "--no-retakes", "--fix-joins"];
    args.extend(extra);
    verify(f, &args)
}

fn command(f: &Fixture) -> Command {
    let current = f.command();
    let Some(baseline) = std::env::var_os("PLASTIC_BF12_BASELINE") else { return current };
    let mut old = Command::new(baseline);
    old.current_dir(&f.dir.0);
    for (key, value) in current.get_envs() {
        if let Some(value) = value { old.env(key, value); } else { old.env_remove(key); }
    }
    old
}

fn verify(f: &Fixture, args: &[&str]) -> Value {
    parse_json(&passed(command(f).arg("--json").args(args.iter().map(|arg| f.expand(arg))).output().unwrap()))
}

#[test]
fn bf12_extends_the_graphic_without_splitting_it() {
    let f = Fixture::new();
    let mut graphics = picture(&Project::load(&f.project).unwrap());
    let mut p = voice(&f, vec![audio("left", 0, 750, 0), audio("right", 750, 1550, 1400)], false);
    p.media.insert("gfx".into(), Media {
        name: "Graphic".into(), path: Default::default(), kind: MediaKind::Code {
            source: fs::read_to_string(f.path("graphic.tsx")).unwrap(),
            width: p.canvas.width, height: p.canvas.height, assets: Default::default(),
        },
    });
    let mut expected = item("graphic", 500, 1300, Content::Code {
        media: "gfx".into(), src_in: Time::ZERO, look: Default::default(),
    });
    graphics.id = "graphics".into();
    graphics.items = vec![expected.clone()];
    p.tracks.insert(0, graphics);
    p.save(&f.project).unwrap();
    let report = fix(&f, &[]);
    assert_eq!(report["fixed_joins"][0]["item"], "left", "{report}");
    let saved = Project::load(&f.project).unwrap();
    expected.end = expected.end + ms(150);
    assert_eq!(saved.tracks[0].items, [expected]);
}

#[test]
fn bf12_extends_an_explicit_music_bed_without_a_break() {
    let f = Fixture::new();
    let mut p = voice(&f, vec![audio("left", 0, 750, 0)], false);
    let mut music = p.tracks[0].clone();
    music.id = "Music".into();
    music.items = vec![audio("bed", 200, 1400, 2300)];
    p.tracks.push(music);
    p.save(&f.project).unwrap();
    let report = fix(&f, &[]);
    assert_eq!(report["fixed_joins"][0]["item"], "left", "{report}");
    let saved = Project::load(&f.project).unwrap();
    assert_eq!(saved.tracks[1].items, [audio("bed", 200, 1550, 2300)]);
}

#[test]
fn bf12_keeps_b_roll_visible_at_its_source_end() {
    let f = Fixture::new();
    let mut picture = picture(&Project::load(&f.project).unwrap());
    let mut p = voice(&f, vec![audio("left", 0, 750, 0)], false);
    let clip = &mut picture.items[0];
    clip.id = "b-roll".into();
    clip.start = ms(500);
    clip.end = ms(1000);
    let Content::Video { media, src_in, speed, audio, .. } = &mut clip.content else { panic!("missing video") };
    let MediaKind::Video { duration, .. } = p.media[media.as_str()].kind else { panic!("missing media") };
    *src_in = duration - ms(500);
    *speed = Default::default();
    *audio = None;
    p.tracks.insert(0, picture);
    p.save(&f.project).unwrap();
    let report = fix(&f, &[]);
    assert_eq!(report["fixed_joins"][0]["item"], "left", "{report}");
    assert_eq!(report["errors"], 0, "{report}");
    let saved = Project::load(&f.project).unwrap();
    assert_eq!(saved.tracks[0].items.len(), 1);
    let kept = find(&saved, "b-roll");
    assert_eq!(kept.end, ms(1150));
    let Content::Video { speed, .. } = kept.content else { panic!("missing video") };
    assert_eq!(speed.source_end, Some(duration));
}

#[test]
fn bf12_keeps_a_low_level_attack_and_reports_the_net_ripple() {
    let f = Fixture::new();
    let p = voice(&f, vec![audio("left", 0, 750, 0), audio("right", 750, 1550, 1400)], true);
    let report = fix(&f, &[]);
    let saved = Project::load(&f.project).unwrap();
    let before = find(&p, "right");
    let right = find(&saved, "right");
    assert_eq!(right.content, before.content, "the quiet attack must not be trimmed");
    assert_eq!(right.start, ms(900));
    assert_eq!(saved.duration() - p.duration(), ms(150));
    assert_eq!(report["fixed_joins"][0]["added_seconds"], 0.15, "{report}");
    assert_eq!(report["ripple_seconds"], 0.15, "{report}");
    assert!(report["fixed_joins"][0]["trimmed_head"].is_null(), "{report}");
}

#[test]
fn bf12_reports_measured_head_silence_separately_from_ripple() {
    let f = Fixture::new();
    let p = voice(&f, vec![audio("left", 0, 750, 0), audio("right", 750, 1550, 1400)], false);
    let report = fix(&f, &[]);
    let fixed = &report["fixed_joins"][0];
    let saved = Project::load(&f.project).unwrap();
    assert_eq!(saved.duration() - p.duration(), ms(50));
    assert_eq!(fixed["restored_seconds"], 0.15, "{fixed}");
    assert_eq!(fixed["added_seconds"], 0.05, "{fixed}");
    let trimmed = &fixed["trimmed_head"];
    assert_eq!(trimmed["item"], "right", "{fixed}");
    assert_eq!(trimmed["source_from"], 1.4);
    assert_eq!(trimmed["source_to"], 1.5);
    assert_eq!(trimmed["seconds"], 0.1);
    assert!(trimmed["peak_block_dbfs"].as_f64().unwrap() <= trimmed["silence_limit_dbfs"].as_f64().unwrap());
}

#[test]
fn bf12_shifts_words_and_segments_at_the_original_join() {
    let f = Fixture::new();
    let mut p = voice(&f, vec![audio("left", 0, 750, 0), audio("right", 750, 1550, 1400)], false);
    let word = |text: &str, start, end| Word { text: text.into(), start: ms(start), end: ms(end) };
    let words = vec![word("One", 50, 90), word("more", 100, 250)];
    let mut caption = p.tracks[0].clone();
    caption.id = "captions".into();
    caption.kind = TrackKind::Caption;
    caption.items = vec![item("cue", 700, 1000, Content::Caption {
        text: "One more".into(), words: words.clone(), style: CaptionStyle {
            preset: "classic".into(), position: None, transform: None, opacity: 1.0,
            segments: vec![CaptionSegment { text: "One more".into(), start: ms(50), end: ms(300), words }],
            highlight: "#ffffff".into(), overrides: Default::default(),
        },
    })];
    p.tracks.push(caption);
    p.save(&f.project).unwrap();
    fix(&f, &[]);
    let saved = Project::load(&f.project).unwrap();
    let Content::Caption { words, style, .. } = &find(&saved, "cue").content else { panic!("missing caption") };
    let expected = vec![word("One", 200, 240), word("more", 250, 400)];
    assert_eq!(*words, expected);
    assert_eq!(style.segments[0].words, expected);
    assert_eq!((style.segments[0].start, style.segments[0].end), (ms(200), ms(450)));
}

#[test]
fn bf12_reports_an_eight_frame_hole_under_a_bubble() {
    let f = Fixture::new();
    let mut p = Project::load(&f.project).unwrap();
    p.canvas.fps = 60;
    let mut picture = picture(&p);
    let mut bubble = picture.clone();
    bubble.id = "bubble".into();
    bubble.items[0].id = "bubble".into();
    bubble.items[0].end = ms(2000);
    let Content::Video { audio, look, .. } = &mut bubble.items[0].content else { panic!("missing video") };
    *audio = None;
    look.transform.scale = 0.3;
    look.transform.x = 500.;
    look.radius_px = 200.;
    picture.items[0].end = ms(766);
    picture.items.push(Item {
        id: "return".into(), start: ms(900), end: ms(2000), ..picture.items[0].clone()
    });
    p.tracks = vec![bubble, picture];
    p.save(&f.project).unwrap();
    let report = verify(&f, &["verify", "$project", "--no-retakes", "--from-time", "0.7", "--to-time", "1"]);
    let findings = report["findings"].as_array().unwrap();
    assert!(findings.iter().any(|f| f["message"].as_str().unwrap().starts_with("black from 0.767s to 0.900s")), "{report}");
    p.tracks[1].items[0].end = ms(900);
    p.save(&f.project).unwrap();
    let covered = f.json(&["verify", "$project", "--no-retakes"]);
    assert!(!covered["findings"].as_array().unwrap().iter()
        .any(|f| f["message"].as_str().unwrap().starts_with("black from")), "{covered}");
}

#[test]
fn bf12_fixes_only_the_edges_in_the_requested_range() {
    let f = Fixture::new();
    let p = voice(&f, vec![audio("outside", 0, 750, 0), audio("inside", 2000, 2750, 0)], false);
    let report = fix(&f, &["--from-time", "2.7", "--to-time", "2.8"]);
    assert_eq!(report["fixed_joins"].as_array().unwrap().len(), 1, "{report}");
    assert_eq!(report["fixed_joins"][0]["item"], "inside", "{report}");
    let saved = Project::load(&f.project).unwrap();
    assert_eq!(find(&saved, "outside"), find(&p, "outside"));
    assert_eq!(find(&saved, "inside").end, ms(2900));
}

fn padded_decoder(f: &Fixture) -> std::ffi::OsString {
    f.write("home/Library/Application Support/plastic/models/ggml-large-v3-turbo-q5_0.bin", "model");
    f.write("library/demo.plastic/transcript.json", r#"[
        {"text":"plans","media":"voice","start":0.60,"end":0.86,"src":[0.60,0.86]}
    ]"#);
    // The recognizer reads the actual WAV length. The primary windows and the
    // padded clipped window say "plan"; only the padded restoration says "plans".
    f.write("bin/whisper-cli", r#"#!/bin/bash
set -euo pipefail
for input in "$@"; do
    case "$input" in
        *.wav)
            duration=$(ffprobe -v error -show_entries stream=duration -of csv=p=0 "$input")
            prefix=
            if awk -v dur="$duration" 'BEGIN { exit !(dur > 1.49 && dur < 1.51) }'; then
                word=plans
                from=900
                to=1170
                lead=We
            elif awk -v dur="$duration" 'BEGIN { exit !(dur > 1.34 && dur < 1.36) }'; then
                word=plan
                from=900
                to=1050
                lead=They
            else
                word=plan
                from=420
                to=700
                lead=
            fi
            if [[ "$BF12_LEADIN_ONLY" == 1 && -n "$lead" ]]; then
                word=plan
                prefix=$(printf '{"text":"%s","offsets":{"from":350,"to":400}},{"text":"make","offsets":{"from":400,"to":600}},{"text":"more","offsets":{"from":650,"to":850}},' "$lead")
            fi
            printf '{"result":{"language":"en"},"transcription":[%s{"text":"%s","offsets":{"from":%s,"to":%s}}]}\n' "$prefix" "$word" "$from" "$to" > "$input.json"
            ;;
    esac
done
"#);
    fs::set_permissions(f.path("bin/whisper-cli"), fs::Permissions::from_mode(0o700)).unwrap();
    std::env::join_paths(std::iter::once(f.path("bin")).chain(
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()),
    )).unwrap()
}

fn fix_with_decoder(f: &Fixture, path: std::ffi::OsString, leadin_only: bool) -> Value {
    parse_json(&passed(command(f).env("PATH", path)
        .env("BF12_LEADIN_ONLY", if leadin_only { "1" } else { "0" })
        .args(["verify", "--json", "--fix-joins", "--no-retakes"])
        .arg(&f.project).output().unwrap()))
}

#[test]
fn bf12_fixes_a_tail_only_confirmed_by_the_padded_window() {
    let f = Fixture::new();
    voice(&f, vec![audio("left", 0, 750, 0)], false);
    let path = padded_decoder(&f);
    let report = fix_with_decoder(&f, path, false);
    assert_eq!(report["fixed_joins"][0]["item"], "left", "{report}");
    assert_eq!(report["fixed_joins"][0]["source_time"], 0.90, "{report}");
    assert_eq!(Project::load(&f.project).unwrap().duration(), ms(900));
}

#[test]
fn bf12_keeps_the_cut_when_only_the_window_lead_in_changes() {
    let f = Fixture::new();
    let p = voice(&f, vec![audio("left", 0, 750, 0)], false);
    let path = padded_decoder(&f);
    let report = fix_with_decoder(&f, path, true);
    assert_eq!(report["joins"][0]["item"], "left", "{report}");
    assert!(report["fixed_joins"].as_array().unwrap().is_empty(), "{report}");
    let saved = Project::load(&f.project).unwrap();
    assert_eq!(find(&saved, "left"), find(&p, "left"));
}

#[test]
fn bf12_discarded_lead_in_cannot_name_a_different_tail_word() {
    let f = Fixture::new();
    let p = voice(&f, vec![audio("left", 0, 450, 300)], false);
    let path = padded_decoder(&f);
    f.write("library/demo.plastic/transcript.json", r#"[
        {"text":"already","media":"voice","start":0.60,"end":0.86,"src":[0.60,0.86]}
    ]"#);
    let report = fix_with_decoder(&f, path, false);
    assert!(report["fixed_joins"].as_array().unwrap().is_empty(), "{report}");
    assert_eq!(report["joins"][0]["item"], "left", "{report}");
    assert_eq!(find(&Project::load(&f.project).unwrap(), "left"), find(&p, "left"));
}

#[test]
fn bf12_checks_a_cached_next_word_time_against_the_acoustic_tail() {
    let f = Fixture::new();
    voice(&f, vec![audio("left", 0, 750, 0)], false);
    let path = padded_decoder(&f);
    f.write("library/demo.plastic/transcript.json", r#"[
        {"text":"plans","media":"voice","start":0.60,"end":0.86,"src":[0.60,0.86]},
        {"text":"later","media":"voice","start":0.82,"end":1.20,"src":[0.82,1.20]}
    ]"#);
    let report = fix_with_decoder(&f, path, false);
    assert_eq!(report["fixed_joins"][0]["source_time"], 0.90, "{report}");
    assert_eq!(Project::load(&f.project).unwrap().duration(), ms(900));
}

#[test]
fn bf12_repairs_the_same_take_seam_without_replaying_the_next_clip() {
    let f = Fixture::new();
    voice(&f, vec![audio("left", 0, 750, 0), audio("right", 750, 1370, 757)], false);
    let path = padded_decoder(&f);
    let report = fix_with_decoder(&f, path, false);
    assert_eq!(report["fixed_joins"][0]["item"], "left", "{report}");
    assert_eq!(report["fixed_joins"][0]["source_time"], 0.757, "{report}");
    let saved = Project::load(&f.project).unwrap();
    let right = find(&saved, "right");
    assert_eq!(right.content.sound().unwrap().1, ms(757));
    assert_eq!(find(&saved, "left").end, right.start);
    assert_eq!(right.start, ms(757));
}

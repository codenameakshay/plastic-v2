#[path = "../../../parity/contracts/support.rs"]
mod support;

use plastic_core::model::{Content, Gain, Item, Media, MediaKind, Project, TrackKind};
use plastic_core::time::Time;
use serde_json::Value;
use std::process::Command;
use support::{Fixture, passed};

fn audio(id: &str, start: i64, end: i64, src_in: i64) -> Item {
    let time = Time::from_millis;
    Item {
        id: id.into(), name: id.into(), start: time(start), end: time(end),
        content: Content::Audio {
            media: "voice".into(), src_in: time(src_in), gain: Gain::UNITY, speed: Default::default(),
        },
        hidden: false, z_index: 0.0, unsupported: Default::default(),
    }
}

fn voice(f: &Fixture, floor: i32, edge: i32, items: Vec<Item>) -> Project {
    let wav = f.path("voice.wav");
    let amp = |db| std::f64::consts::SQRT_2 * 10_f64.powf(f64::from(db) / 20.0);
    let signal = format!(r"aevalsrc={floor}*sin(2*PI*1200*t)+sin(2*PI*440*t)*({body}*(gte(t\,0.30)*lt(t\,0.60)+gte(t\,1.80)*lt(t\,2.12)+gte(t\,2.50)*lt(t\,2.80))+{edge}*(gte(t\,0.60)*lt(t\,0.90)+gte(t\,1.50)*lt(t\,1.80)+gte(t\,2.84)*lt(t\,3.14)+gte(t\,4.00)*lt(t\,5.50))):s=48000:d=6",
        floor = amp(floor), body = amp(-18), edge = amp(edge));
    passed(Command::new("ffmpeg").args(["-nostdin", "-y", "-v", "error", "-f", "lavfi", "-i", &signal,
        "-c:a", "pcm_f32le"]).arg(&wav).output().unwrap());
    let mut p = Project::load(&f.project).unwrap();
    p.tracks.truncate(1);
    p.tracks[0].kind = TrackKind::Audio;
    p.tracks[0].items = items;
    p.media.insert("voice".into(), Media {
        name: "Voice".into(), path: wav, kind: MediaKind::Audio { duration: Time::from_millis(6000) },
    });
    p.save(&f.project).unwrap();
    p
}

fn edge<'a>(report: &'a Value, id: &str, side: &str) -> &'a Value {
    report["joins"].as_array().unwrap().iter().find(|edge| edge["item"] == id && edge["side"] == side)
        .unwrap_or_else(|| panic!("missing {id}:{side} in {report}"))
}

fn near(value: &Value, expected: f64) {
    let actual = value.as_f64().unwrap_or_else(|| panic!("expected {expected}, got {value}"));
    assert!((actual - expected).abs() <= 0.011, "expected {expected}, got {actual}");
}

#[test]
fn bf10_reports_quiet_tail_onset_and_closure_but_not_a_clean_cut() {
    let f = Fixture::new();
    voice(&f, -70, -45, vec![
        audio("tail", 0, 750, 0), audio("onset", 2000, 2700, 1650),
        audio("closure", 3000, 3500, 2300),
    ]);
    let report = f.json(&["verify", "$project"]);
    for (id, side, to_ms) in [("tail", "out", 900), ("onset", "in", 1500), ("closure", "out", 3140)] {
        near(&edge(&report, id, side)["fix"]["source_time"], Time::from_millis(to_ms).secs());
    }
    assert_eq!(report["joins"].as_array().unwrap().len(), 3, "{report}");
    voice(&f, -70, -45, vec![audio("clean", 0, 900, 0)]);
    let clean = f.json(&["verify", "$project"]);
    assert!(clean["joins"].as_array().unwrap().is_empty(), "{clean}");
}

#[test]
fn bf10_distinguishes_speech_from_a_noisy_source_floor() {
    let f = Fixture::new();
    voice(&f, -50, -34, vec![
        audio("speech", 0, 750, 0), audio("floor", 1000, 1400, 1000), audio("steady", 2000, 2100, 4700),
    ]);
    let report = f.json(&["verify", "$project"]);
    near(&edge(&report, "speech", "out")["fix"]["source_time"], 0.90);
    assert_eq!(edge(&report, "steady", "in")["message"], "mid-speech join");
    assert_eq!(edge(&report, "steady", "out")["message"], "mid-speech join");
    assert_eq!(report["joins"].as_array().unwrap().len(), 3, "{report}");
}

#[test]
fn bf10_fix_joins_uses_the_next_silent_head_without_ripple() {
    let f = Fixture::new();
    let p = voice(&f, -70, -45, vec![
        audio("left", 0, 750, 0), audio("right", 750, 1900, 1100), audio("later", 2100, 2350, 3500),
    ]);
    let report = f.json(&["verify", "$project", "--fix-joins"]);
    assert_eq!(report["fixed_joins"][0]["item"], "left", "{report}");
    assert_eq!(report["joins"].as_array().unwrap().len(), 0, "{report}");
    let saved = Project::load(&f.project).unwrap();
    let items = &saved.tracks[0].items;
    near(&items[0].end.secs().into(), 0.90);
    assert_eq!(items[0].end, items[1].start);
    assert_eq!(items[1].content.sound().unwrap().1 - Time::from_millis(1100), items[1].start - Time::from_millis(750));
    assert_eq!(items[1].end, Time::from_millis(1900));
    assert_eq!(items[2], p.tracks[0].items[2]);
    assert_eq!(saved.duration(), p.duration());
    f.json(&["undo", "$project"]);
    assert_eq!(Project::load(&f.project).unwrap(), p);
}

#[test]
fn bf10_fix_joins_ripples_only_what_the_silent_head_cannot_fit() {
    let f = Fixture::new();
    voice(&f, -70, -45, vec![
        audio("left", 0, 750, 0), audio("right", 750, 1800, 1400), audio("later", 2100, 2350, 3500),
    ]);
    let report = f.json(&["jumpcut", "$project", "--snap-joins"]);
    assert_eq!(report["fixed_joins"][0]["item"], "left", "{report}");
    let saved = Project::load(&f.project).unwrap();
    let items = &saved.tracks[0].items;
    near(&items[0].end.secs().into(), 0.90);
    assert_eq!(items[0].end, items[1].start);
    near(&items[1].content.sound().unwrap().1.secs().into(), 1.50);
    near(&items[1].end.secs().into(), 1.85);
    near(&items[2].start.secs().into(), 2.15);
}

#[test]
fn bf10_repairs_only_the_gap_with_an_output_frame() {
    let f = Fixture::new();
    let mut p = Project::load(&f.project).unwrap();
    p.canvas.fps = 60;
    p.tracks[0].items.clear();
    let track = &mut p.tracks[1];
    let make = |id: &str, start, end| {
        let mut item = track.items[0].clone();
        item.id = id.into();
        item.start = Time::from_millis(start);
        item.end = Time::from_millis(end);
        let Content::Video { src_in, audio, .. } = &mut item.content else {
            panic!("expected fixture video");
        };
        *src_in = item.start;
        *audio = None;
        item
    };
    track.items = vec![make("left", 0, 990), make("middle", 1004, 1496), make("right", 1500, 2000)];
    p.save(&f.project).unwrap();

    let gaps = |report: serde_json::Value| {
        report["findings"].as_array().unwrap().iter().filter(|entry| {
            entry["message"].as_str().unwrap().starts_with("track gap")
        }).cloned().collect::<Vec<_>>()
    };
    let before = gaps(f.json(&["verify", "$project"]));
    assert_eq!(before.len(), 1, "{before:?}");
    let message = before[0]["message"].as_str().unwrap();
    assert!(message.contains("0.990") && message.contains("1.004"), "{message}");
    assert_eq!(before[0]["item"], "left");

    let repaired = f.json(&["verify", "$project", "--fix-joins"]);
    assert_eq!(repaired["fixed_joins"][0]["item"], "left", "{repaired}");
    assert!(gaps(repaired).is_empty());
    let saved = Project::load(&f.project).unwrap();
    p.tracks[1].items[0].end = Time::from_millis(1004);
    assert_eq!(saved, p, "only the earlier clip's out point can move");
}

#[test]
fn bf10_reports_a_default_export_gap_without_inventing_source() {
    let f = Fixture::new();
    let mut p = Project::load(&f.project).unwrap();
    p.canvas.fps = 24;
    p.tracks[0].items.clear();
    let track = &mut p.tracks[1];
    let mut left = track.items[0].clone();
    let mut right = left.clone();
    right.id = "right".into();
    right.start = Time::from_millis(1037);
    right.end = Time::from_millis(2000);
    left.end = Time::from_millis(1030);
    let Content::Video { media, src_in, audio, .. } = &mut left.content else { panic!("expected fixture video"); };
    let MediaKind::Video { duration, .. } = p.media[media.as_str()].kind else { panic!("expected fixture media"); };
    *src_in = duration - left.end;
    *audio = None;
    if let Content::Video { audio, .. } = &mut right.content {
        *audio = None;
    }
    track.items = vec![left, right];
    p.save(&f.project).unwrap();
    let report = f.json(&["verify", "$project", "--fix-joins"]);
    let finding = report["findings"].as_array().unwrap().iter().find(|entry| {
        entry["message"].as_str().unwrap().starts_with("track gap")
    }).unwrap_or_else(|| panic!("the default export loses a frame: {report}"));
    assert!(finding["message"].as_str().unwrap().contains("30 fps"), "{finding}");
    assert!(finding["fix"].as_str().unwrap().contains("no source to extend"), "{finding}");
    assert!(report["fixed_joins"].as_array().unwrap().is_empty());
    assert_eq!(Project::load(&f.project).unwrap(), p);
}

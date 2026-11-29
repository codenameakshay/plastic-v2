#[path = "../../../parity/contracts/support.rs"]
mod support;

use plastic_core::model::{Content, Gain, Item, Media, MediaKind, Project, TrackKind};
use plastic_core::time::Time;
use serde_json::json;
use std::process::Command;
use support::{Fixture, passed};

fn seconds(sec: f64) -> Time {
    Time::try_from_secs(sec).unwrap()
}

#[test]
fn bf1_fix_joins_leaves_duplicate_retaken_and_breath_audio_cut() {
    let f = Fixture::new();
    let wav = f.path("voice.wav");
    passed(Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-f", "lavfi", "-i",
            r"aevalsrc=0.5*sin(2*PI*1000*t)*between(t\,2.52\,3.3):s=48000:d=4"])
        .arg(&wav).output().unwrap());
    let original = Project::load(&f.project).unwrap();
    for (name, left_src, removed, kept, reason, expected) in [
        ("parent", 1.1, "the parent", "the parent", None, "repeat words"),
        ("machine", 1.1, "Machine.", "machine", None, "repeat words"),
        ("retake", 1.1, "Now coming to", "wait", Some("retake"), "recorded retake"),
        ("breath", 0.0, "", "", None, "long source skip"),
        ("filler", 1.1, "um", "next", Some("filler"), "recorded retake or filler"),
    ] {
        let mut p = original.clone();
        p.tracks.truncate(1);
        let track = &mut p.tracks[0];
        track.kind = TrackKind::Audio;
        p.media.insert("voice".into(), Media {
            name: "Voice".into(), path: wav.clone(),
            kind: MediaKind::Audio { duration: seconds(4.0) },
        });
        let audio = |id: &str, start: f64, end: f64, src_in: f64| Item {
            name: id.into(), id: id.into(), start: seconds(start), end: seconds(end),
            content: Content::Audio {
                media: "voice".into(), src_in: seconds(src_in),
                gain: Gain::UNITY, speed: Default::default(),
            },
            hidden: false, z_index: 0.0, unsupported: Default::default(),
        };
        let mut right = audio("right", 1.0, 1.7, 3.0);
        if let Some(reason) = reason {
            right.unsupported.insert("plastic_jumpcut".into(), json!([{
                "media": "voice", "from": 2.55, "to": 3.0, "reason": reason,
                "words": [removed]
            }]));
        }
        track.items = vec![audio("left", 0.0, 1.0, left_src), right];
        p.save(&f.project).unwrap();
        let mut words = Vec::new();
        if !kept.is_empty() {
            words.push(json!({"text":kept,"start":1.88,"end":2.04,"media":"voice","src":[1.88,2.04]}));
        }
        if !removed.is_empty() {
            words.push(json!({"text":removed,"start":2.60,"end":2.88,"media":"voice","src":[2.60,2.88]}));
        }
        f.write("library/demo.plastic/transcript.json", &json!(words).to_string());
        let before = f.json(&["verify", "$project"]);
        let edge = before["joins"].as_array().unwrap().iter()
            .find(|edge| edge["item"] == "right" && edge["side"] == "in")
            .unwrap_or_else(|| panic!("{name}: no flagged edge in {before}"));
        assert!(edge["fix"].is_null(), "{name}: {edge}");
        assert!(edge["kept_reason"].as_str().unwrap().contains(expected), "{name}: {edge}");
        let repaired = f.json(&["verify", "$project", "--fix-joins"]);
        assert_eq!(repaired["fixed_joins"], json!([]), "{name}: {repaired}");
        assert_eq!(repaired["healed_joins"], json!([]), "{name}: {repaired}");
        let saved = Project::load(&f.project).unwrap();
        let right = saved.tracks[0].items.iter().find(|i| i.id == "right").unwrap();
        assert_eq!(right.content.sound().unwrap().1, seconds(3.0), "{name}");
    }
}

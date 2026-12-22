#[path = "../../../parity/contracts/support.rs"]
mod support;

use plastic_core::model::{Content, Gain, Item, Media, MediaKind, Project};
use plastic_core::time::Time;
use serde_json::{Value, json};
use std::fs::{self, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
use std::path::Path;
use std::process::Command;
use support::{Fixture, parse_json, passed};

const CATALOG: &str = include_str!("fixtures/bf14-picture-flash-catalog.json");

fn seconds(value: f64) -> Time {
    Time::try_from_secs(value).expect("finite catalog time")
}

fn run(f: &Fixture, args: &[&str]) -> Value {
    let current = f.command();
    let mut command = if let Some(bin) = std::env::var_os("PLASTIC_BF14_BASELINE") {
        let mut old = Command::new(bin);
        old.current_dir(&f.dir.0);
        for (key, value) in current.get_envs() {
            if let Some(value) = value { old.env(key, value); } else { old.env_remove(key); }
        }
        old
    } else { current };
    parse_json(&passed(command.arg("--json").args(args.iter().map(|s| f.expand(s))).output().unwrap()))
}

fn camera(project: &Project) -> &plastic_core::model::Track {
    project.tracks.iter().find(|track| track.items.iter().any(|item| matches!(item.content, Content::Video { .. }))).unwrap()
}

const SAMPLE_RATE: u64 = 48_000;
const AUDIO_DURATION_SECONDS: u64 = 5_000;

fn init_sparse_wave(path: &Path) {
    let data_bytes = AUDIO_DURATION_SECONDS * SAMPLE_RATE * 2;
    let mut file = fs::File::create(path).unwrap();
    file.write_all(b"RIFF").unwrap();
    file.write_all(&((36 + data_bytes) as u32).to_le_bytes()).unwrap();
    file.write_all(b"WAVEfmt ").unwrap();
    file.write_all(&16_u32.to_le_bytes()).unwrap();
    file.write_all(&1_u16.to_le_bytes()).unwrap();
    file.write_all(&1_u16.to_le_bytes()).unwrap();
    file.write_all(&(SAMPLE_RATE as u32).to_le_bytes()).unwrap();
    file.write_all(&((SAMPLE_RATE * 2) as u32).to_le_bytes()).unwrap();
    file.write_all(&2_u16.to_le_bytes()).unwrap();
    file.write_all(&16_u16.to_le_bytes()).unwrap();
    file.write_all(b"data").unwrap();
    file.write_all(&(data_bytes as u32).to_le_bytes()).unwrap();
    file.set_len(44 + data_bytes).unwrap();
}

fn write_signal(path: &Path, source: f64, duration: f64, rms_db: f64, peak_db: f64) {
    let count = (duration * SAMPLE_RATE as f64).round() as usize;
    let peak_count = (SAMPLE_RATE as usize / 50).min(count);
    let rms = 10.0_f64.powf(rms_db / 20.0);
    let peak = 10.0_f64.powf(peak_db.max(rms_db) / 20.0);
    let remainder = if count > peak_count {
        ((count as f64 * rms * rms - peak_count as f64 * peak * peak)
            / (count - peak_count) as f64).max(0.0).sqrt()
    } else { peak };
    let mut file = OpenOptions::new().write(true).open(path).unwrap();
    file.seek(SeekFrom::Start(44 + (source * SAMPLE_RATE as f64).round() as u64 * 2)).unwrap();
    for index in 0..count {
        let value = if index < peak_count { peak } else { remainder };
        let sample = (value * i16::MAX as f64).round().clamp(i16::MIN as f64, i16::MAX as f64) as i16;
        file.write_all(&sample.to_le_bytes()).unwrap();
    }
}

fn clip(template: &Item, id: &str, start: f64, end: f64, source: f64, scale: f32) -> Item {
    let mut item = template.clone();
    item.id = id.into();
    item.name = id.into();
    item.start = seconds(start);
    item.end = seconds(end);
    let Content::Video { src_in, audio, look, .. } = &mut item.content else { panic!("catalog fixture expects video") };
    *src_in = seconds(source);
    *audio = None;
    look.transform.scale = scale;
    item
}

fn add_audio(item: &mut Item) {
    let Content::Video { audio, audio_source, .. } = &mut item.content else { unreachable!() };
    *audio = Some(Gain::UNITY);
    *audio_source = Some("catalog-audio".into());
}

fn rows<'a>(report: &'a Value, key: &str) -> &'a [Value] {
    report[key].as_array().unwrap_or_else(|| panic!("missing {key}: {report}"))
}

#[test]
fn bf14_catalog_matches_the_reported_clip_categories() {
    let catalog: Value = serde_json::from_str(CATALOG).unwrap();
    let f = Fixture::new();
    let mut project = Project::load(&f.project).unwrap();
    let template = camera(&project).items[0].clone();
    let neighbor = catalog["synthetic_neighbor_seconds"].as_f64().unwrap();
    let audio_path = f.path("catalog-audio.wav");
    init_sparse_wave(&audio_path);
    project.media.insert("catalog-audio".into(), Media {
        name: "Synthetic catalog PCM".into(), path: audio_path.clone(),
        kind: MediaKind::Audio { duration: seconds(AUDIO_DURATION_SECONDS as f64) },
    });
    let video_path = f.path("catalog-camera.mp4");
    passed(Command::new("ffmpeg").args([
        "-nostdin", "-v", "error", "-f", "lavfi", "-i", "testsrc=size=160x90:rate=1:duration=5000",
        "-c:v", "libx264", "-pix_fmt", "yuv420p", "-threads", "1",
    ]).arg(&video_path).output().unwrap());
    let media = project.media.get_mut(template.content.media().unwrap()).unwrap();
    media.path = video_path;
    let MediaKind::Video { duration, has_audio, .. } = &mut media.kind else { unreachable!() };
    *duration = seconds(AUDIO_DURATION_SECONDS as f64);
    *has_audio = false;

    let slivers = rows(&catalog, "silent_slivers");
    let keys = rows(&catalog, "keyframe_kept");
    let speech = rows(&catalog, "quiet_speech");
    let pops = rows(&catalog, "framing_pops");
    assert_eq!((slivers.len(), pops.len(), keys.len(), speech.len()), (45, 6, 5, 7));
    let pairs = rows(&catalog, "contiguous_pairs");
    assert_eq!(pairs.len(), 6);
    let mut clips = Vec::new();
    let mut sum = Time::ZERO;
    for row in slivers {
        let id = row["id"].as_str().unwrap();
        let start = row["timeline_start"].as_f64().unwrap();
        let end = row["timeline_end"].as_f64().unwrap();
        let source = row["source_in"].as_f64().unwrap();
        let source_out = row["source_out"].as_f64().unwrap();
        if start > 0.0 && !pairs.iter().any(|pair| pair["right"] == id) {
            clips.push(clip(&template, &format!("before-{id}"), start - neighbor, start, source + 13.7, 1.0));
        }
        let mut silent = clip(&template, id, start, end, source, 1.0);
        write_signal(&audio_path, source, end - start, row["rms_db"].as_f64().unwrap(), row["peak20ms_db"].as_f64().unwrap());
        add_audio(&mut silent);
        clips.push(silent);
        if !pairs.iter().any(|pair| pair["left"] == id) {
            clips.push(clip(&template, &format!("after-{id}"), end, end + neighbor, source_out + 17.3, 1.0));
        }
        sum = sum + (seconds(end) - seconds(start));
    }

    // The catalog omits neighbor trims and some durations. Give each remaining
    // observation its own window so entries from different revisions do not overlap.
    let mut transcript = Vec::new();
    for (index, row) in keys.iter().chain(speech).enumerate() {
        let id = row["id"].as_str().unwrap();
        let start = 900.0 + index as f64 * 2.0;
        let end = start + 0.16;
        let source = 3_000.0 + index as f64;
        clips.push(clip(&template, &format!("before-{id}"), start - neighbor, start, source + 100.0, 1.12));
        let mut shot = clip(&template, id, start, end, source, 1.0);
        if index < keys.len() {
            let Content::Video { look, .. } = &mut shot.content else { unreachable!() };
            look.keyframes.push(plastic_core::model::KeyframeTrack {
                property: plastic_core::model::KeyProp::Scale,
                keyframes: vec![
                    plastic_core::model::Keyframe { time: Time::ZERO, value: 0.4, ease: None },
                    plastic_core::model::Keyframe { time: Time::from_millis(150), value: 0.8, ease: None },
                ],
                ease_in_out: false,
                repeat: None,
            });
        } else {
            transcript.push(json!({"text":"word", "media":"catalog-audio",
                "start":start, "end":end, "src":[source, source + 0.16]}));
            let rms = row["rms_db"].as_f64().unwrap();
            write_signal(&audio_path, source, 0.16, rms, rms);
        }
        add_audio(&mut shot);
        clips.push(shot);
        clips.push(clip(&template, &format!("after-{id}"), end, end + neighbor, source + 120.0, 1.12));
    }

    let mut track = camera(&project).clone();
    track.items = clips;
    project.tracks = vec![track];
    project.save(&f.project).unwrap();
    f.write("library/demo.plastic/transcript.json", &Value::Array(transcript).to_string());
    let find = |p: &Project, id: &str| p.tracks[0].items.iter().position(|item| item.id == id);

    for pair in pairs {
        let left = &project.tracks[0].items[find(&project, pair["left"].as_str().unwrap()).unwrap()];
        let right = &project.tracks[0].items[find(&project, pair["right"].as_str().unwrap()).unwrap()];
        let Content::Video { src_in: left_in, .. } = left.content else { unreachable!() };
        let Content::Video { src_in: right_in, .. } = right.content else { unreachable!() };
        assert_eq!(left.end, right.start);
        assert_eq!(right_in, seconds(pair["source_boundary"].as_f64().unwrap()));
        assert!((left_in + left.end - left.start - right_in).secs().abs() < 0.001);
    }

    let report = run(&f, &["verify", "$project", "--no-retakes"]);
    let flashes = rows(&report, "picture_flashes");
    let ids = |rows: &[Value]| rows.iter().map(|row| row["item"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
    let expected: Vec<_> = slivers.iter().chain(keys).map(|row| row["id"].as_str().unwrap().to_owned()).collect();
    let got = ids(flashes);
    let missing: Vec<_> = expected.iter().filter(|id| !got.contains(id)).collect();
    let extra: Vec<_> = got.iter().filter(|id| !expected.contains(id)).collect();
    assert!(missing.is_empty() && extra.is_empty() && got.len() == 50,
        "expected 45 silent flashes and 5 kept keyframes, got {}; missing {missing:?}; extra {extra:?}", got.len());
    for row in flashes {
        assert_eq!(row["reason"], "silent picture flash");
        if keys.iter().any(|key| key["id"] == row["item"]) {
            assert!(row["kept_reason"].as_str().unwrap_or_default().contains("keyframes"), "{row}");
        } else {
            let sliver = slivers.iter().find(|sliver| sliver["id"] == row["item"]).unwrap();
            for (reported, input) in [("timeline_from", "timeline_start"), ("timeline_to", "timeline_end")] {
                assert!((row[reported].as_f64().unwrap() - sliver[input].as_f64().unwrap()).abs() < 2e-9, "{row}");
            }
            assert!(row["kept_reason"].is_null(), "{row}");
        }
    }
    let pair = &pairs[0];
    let left = &project.tracks[0].items[find(&project, pair["left"].as_str().unwrap()).unwrap()];
    let from = left.start.secs().to_string();
    let to = left.end.secs().to_string();
    let scoped = run(&f, &["verify", "$project", "--no-retakes", "--fix-joins", "--from-time", &from, "--to-time", &to]);
    assert_eq!(ids(rows(&scoped, "picture_flashes")).as_slice(), std::slice::from_ref(&left.id));
    assert_eq!(scoped["picture_flashes"][0]["kept_reason"], "the range does not include the whole flash");
    assert_eq!(scoped["ripple_seconds"], 0.0);
    assert!(rows(&scoped, "fixed_picture_flashes").is_empty());

    let fixed = run(&f, &["verify", "$project", "--no-retakes", "--fix-joins"]);
    assert_eq!(ids(rows(&fixed, "fixed_picture_flashes")), expected[..45]);
    assert!((sum.secs() - catalog["expected_silent_ripple_seconds"].as_f64().unwrap()).abs() < 1e-8);
    assert_eq!(fixed["ripple_seconds"], -sum.secs());
    let saved = Project::load(&f.project).unwrap();
    assert_eq!(saved.duration(), project.duration() - sum);
    assert_eq!(saved.item_count(), project.item_count() - 45);
    let removed: Vec<_> = project.tracks[0].items.iter()
        .filter(|item| expected[..45].contains(&item.id)).collect();
    for original in &project.tracks[0].items {
        if expected[..45].contains(&original.id) {
            assert!(find(&saved, &original.id).is_none());
        } else {
            let kept = &saved.tracks[0].items[find(&saved, &original.id).unwrap()];
            let shift = removed.iter().filter(|item| item.end <= original.start)
                .fold(Time::ZERO, |total, item| total + (item.end - item.start));
            assert_eq!((kept.start, kept.end, &kept.content),
                (original.start - shift, original.end - shift, &original.content), "{}", original.id);
        }
    }

    let mut clips = Vec::new();
    for (index, row) in pops.iter().enumerate() {
        let start = index as f64 * 2.0 + 0.5;
        let length = row["duration"].as_f64().unwrap();
        let end = start + length;
        let source = 4_000.0 + index as f64;
        let from = row["from_scale"].as_f64().unwrap() as f32;
        let to = row["to_scale"].as_f64().unwrap() as f32;
        let same_take = row["same_take"].as_bool().unwrap();
        clips.push(clip(&template, &format!("before-pop-{index}"), start - neighbor, start, source + 100.0,
            if same_take { to } else { 0.4 }));
        let mut pop = clip(&template, &format!("pop-{index}"), start, end, source, from);
        if !same_take {
            write_signal(&audio_path, source, length, -47.0, -47.0);
            add_audio(&mut pop);
        }
        clips.push(pop);
        let mut next = clip(&template, &format!("after-pop-{index}"), end, end + neighbor,
            if same_take { source + length } else { source + 120.0 }, to);
        let Content::Video { look, .. } = &mut next.content else { unreachable!() };
        look.transform.y = row["to_y"].as_f64().unwrap() as f32;
        clips.push(next);
    }
    project.tracks[0].items = clips;
    project.save(&f.project).unwrap();
    let report = run(&f, &["verify", "$project", "--no-retakes"]);
    let pop_ids: Vec<_> = (0..6).map(|i| format!("pop-{i}")).collect();
    assert_eq!(ids(rows(&report, "picture_flashes")), pop_ids, "{report}");
    assert!(rows(&report, "picture_flashes").iter().all(|row| row["reason"] == "framing pop" && row["kept_reason"].is_null()));
    let fixed = run(&f, &["verify", "$project", "--no-retakes", "--fix-joins"]);
    assert_eq!(ids(rows(&fixed, "fixed_picture_flashes")), pop_ids, "{fixed}");
    assert_eq!(fixed["ripple_seconds"], 0.0);
    let saved = Project::load(&f.project).unwrap();
    assert_eq!(saved.duration(), project.duration());
    assert_eq!(saved.item_count(), project.item_count());
    for (before, after) in project.tracks[0].items.iter().zip(&saved.tracks[0].items) {
        assert_eq!((&before.id, before.start, before.end), (&after.id, after.start, after.end));
        if let Some(index) = before.id.strip_prefix("pop-") {
            let Content::Video { look, .. } = &after.content else { unreachable!() };
            let Content::Video { look: next, .. } = &saved.tracks[0].items[find(&saved, &format!("after-pop-{index}")).unwrap()].content else { unreachable!() };
            assert_eq!(look.transform, next.transform, "{}", before.id);
        } else {
            assert_eq!(before.content, after.content);
        }
    }
}

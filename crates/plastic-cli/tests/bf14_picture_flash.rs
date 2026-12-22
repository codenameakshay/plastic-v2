#[path = "../../../parity/contracts/support.rs"]
mod support;

use plastic_core::model::{CaptionStyle, Content, Crop, Gain, Item, KeyProp, Keyframe, KeyframeTrack, Marker, Media, MediaKind, Project, TextStyle, TrackKind, TransformAnchor, Word};
use plastic_core::time::Time;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::process::Command;
use support::{Fixture, parse_json, passed};

fn ms(n: i64) -> Time {
    Time::from_millis(n)
}

fn cli(f: &Fixture, args: &[&str]) -> Value {
    let current = f.command();
    let mut cmd = if let Some(bin) = std::env::var_os("PLASTIC_BF14_BASELINE") {
        let mut old = Command::new(bin);
        old.current_dir(&f.dir.0);
        for (key, value) in current.get_envs() {
            if let Some(value) = value { old.env(key, value); } else { old.env_remove(key); }
        }
        old
    } else { current };
    parse_json(&passed(cmd.arg("--json").args(args.iter().map(|arg| f.expand(arg))).output().unwrap()))
}

fn camera(p: &Project) -> &plastic_core::model::Track {
    p.tracks.iter().find(|track| track.items.iter().any(|item| matches!(item.content, Content::Video { .. }))).unwrap()
}

fn clip(template: &Item, id: &str, start: i64, end: i64, source: i64, scale: f32) -> Item {
    let mut item = template.clone();
    item.id = id.into();
    item.name = id.into();
    item.start = ms(start);
    item.end = ms(end);
    let Content::Video { src_in, audio, look, .. } = &mut item.content else { panic!("expected video") };
    *src_in = ms(source);
    *audio = None;
    look.transform.scale = scale;
    item
}

fn install(f: &Fixture, p: &mut Project, items: Vec<Item>) {
    let mut track = camera(p).clone();
    track.id = "camera".into();
    track.name = "Camera".into();
    track.items = items;
    p.tracks = vec![track];
    p.save(&f.project).unwrap();
}

fn fixture(f: &Fixture) -> Project {
    let mut p = Project::load(&f.project).unwrap();
    let template = camera(&p).items[0].clone();
    let mut pop = clip(&template, "pop", 2500, 2535, 1200, 1.0);
    let Content::Video { look, .. } = &mut pop.content else { unreachable!() };
    look.opacity = 0.8;
    let mut right = clip(&template, "right", 2535, 3300, 1235, 1.12);
    let Content::Video { look, .. } = &mut right.content else { unreachable!() };
    look.transform.y = 5.0;
    look.anchor = Some(TransformAnchor { x: 0.1, y: 0.0 });
    look.crop = Crop { left: 0.1, ..Default::default() };
    look.radius_px = 12.0;
    install(f, &mut p, vec![
        clip(&template, "left", 0, 800, 0, 1.12),
        clip(&template, "silent-a", 800, 880, 1100, 1.0),
        clip(&template, "middle", 880, 1680, 300, 1.0),
        clip(&template, "silent-b", 1680, 1746, 1500, 1.0),
        clip(&template, "punch", 1746, 2500, 450, 1.12),
        pop,
        right,
    ]);
    p
}

fn rows<'a>(report: &'a Value, key: &str) -> &'a [Value] {
    report[key].as_array().unwrap_or_else(|| panic!("missing {key}: {report}"))
}

fn item<'a>(p: &'a Project, id: &str) -> &'a Item {
    p.tracks.iter().flat_map(|t| &t.items).find(|i| i.id == id).unwrap_or_else(|| panic!("missing {id}"))
}

#[test]
fn bf14_quick_and_full_find_both_reasons() {
    let f = Fixture::new();
    fixture(&f);
    let quick = cli(&f, &["verify", "$project", "--no-retakes"]);
    let full = cli(&f, &["verify", "$project"]);
    assert_eq!(quick["picture_flashes"], full["picture_flashes"]);
    let flashes = rows(&quick, "picture_flashes");
    assert_eq!(flashes.len(), 3, "{quick}");
    for (row, (id, start, end, duration, reason, fix)) in flashes.iter().zip([
        ("silent-a", 0.8, 0.88, 0.08, "silent picture flash", "Ripple-delete"),
        ("silent-b", 1.68, 1.746, 0.066, "silent picture flash", "Ripple-delete"),
        ("pop", 2.5, 2.535, 0.035, "framing pop", "following clip"),
    ]) {
        assert_eq!(row["item"], id);
        assert_eq!(row["timeline_from"], start);
        assert_eq!(row["timeline_to"], end);
        assert_eq!(row["duration"], duration);
        assert_eq!(row["reason"], reason);
        assert!(row["fix"].as_str().unwrap().contains(fix), "{row}");
        assert!(rows(&quick, "findings").iter().any(|finding| {
            finding["item"] == id && finding["severity"] == "warning"
                && finding["message"].as_str().unwrap().contains(reason)
        }));
    }
}

fn animate_between(property: KeyProp, end: i64, from: f32, to: f32) -> KeyframeTrack {
    KeyframeTrack {
        property,
        keyframes: vec![Keyframe { time: Time::ZERO, value: from, ease: None }, Keyframe { time: ms(end), value: to, ease: None }],
        ease_in_out: false,
        repeat: None,
    }
}

#[test]
fn bf14_keeps_the_contiguous_camera_bubble_fade_in() {
    let f = Fixture::new();
    let mut p = Project::load(&f.project).unwrap();
    let template = camera(&p).items[0].clone();
    let media = p.media.get_mut(template.content.media().unwrap()).unwrap();
    let path = f.path("long-camera.mp4");
    passed(Command::new("ffmpeg").args([
        "-nostdin", "-v", "error", "-f", "lavfi", "-i", "color=s=160x90:r=1:d=503",
        "-c:v", "libx264", "-threads", "1",
    ]).arg(&path).output().unwrap());
    media.path = path;
    let MediaKind::Video { duration, has_audio, .. } = &mut media.kind else { unreachable!() };
    *duration = ms(503000);
    *has_audio = false;
    let mut fade = clip(&template, "item-36252-26", 93967, 94047, 501195, 0.5333);
    let Content::Video { look, .. } = &mut fade.content else { unreachable!() };
    look.transform.x = 740.0;
    look.transform.y = 320.0;
    look.radius_px = 9999.0;
    look.keyframes = vec![
        animate_between(KeyProp::Opacity, 80, 0.05, 0.32),
        animate_between(KeyProp::Scale, 80, 0.5026, 0.509),
    ];
    let mut following = fade.clone();
    following.id = "item-36252-26~2".into();
    following.start = ms(94047);
    following.end = ms(94747);
    let Content::Video { src_in, look, .. } = &mut following.content else { unreachable!() };
    *src_in = ms(501275);
    look.keyframes = vec![
        animate_between(KeyProp::Opacity, 200, 0.32, 1.0),
        animate_between(KeyProp::Scale, 200, 0.509, 0.5333),
    ];
    let full_frame = clip(&template, "full-frame", 93000, 93967, 499500, 1.0);
    install(&f, &mut p, vec![full_frame, fade, following]);

    let report = cli(&f, &["verify", "$project", "--no-retakes"]);
    assert_eq!(report["picture_flashes"], json!([]), "{report}");
    let report = cli(&f, &["verify", "$project", "--no-retakes", "--fix-joins", "--from-time", "93.967", "--to-time", "94.047"]);
    assert_eq!(report["picture_flashes"], json!([]), "{report}");
    assert_eq!(report["fixed_picture_flashes"], json!([]), "{report}");
    assert_eq!(Project::load(&f.project).unwrap(), p);

    let next = &mut p.tracks[0].items[2];
    let Content::Video { look, .. } = &mut next.content else { unreachable!() };
    look.keyframes.clear();
    p.save(&f.project).unwrap();
    let report = cli(&f, &["verify", "$project", "--no-retakes"]);
    assert_eq!(report["picture_flashes"], json!([]), "{report}");
}

#[test]
fn bf14_compares_the_animated_exit_and_keeps_a_real_pop_for_review() {
    let f = Fixture::new();
    let mut p = fixture(&f);
    let right = item(&p, "right").clone();
    let Content::Video { look: right, .. } = right.content else { unreachable!() };
    let pop = p.tracks[0].items.iter_mut().find(|item| item.id == "pop").unwrap();
    let Content::Video { look, .. } = &mut pop.content else { unreachable!() };
    (look.transform.y, look.anchor, look.crop, look.radius_px) =
        (right.transform.y, right.anchor, right.crop, right.radius_px);
    look.keyframes = vec![animate_between(KeyProp::Scale, 35, 0.8, right.transform.scale)];
    p.save(&f.project).unwrap();

    let args = ["verify", "$project", "--no-retakes", "--from-time", "2.5", "--to-time", "2.51"];
    let seamless = cli(&f, &args);
    assert_eq!(seamless["picture_flashes"], json!([]), "{seamless}");

    let pop = p.tracks[0].items.iter_mut().find(|item| item.id == "pop").unwrap();
    let Content::Video { look, .. } = &mut pop.content else { unreachable!() };
    look.keyframes[0].keyframes[1].value = 0.9;
    p.save(&f.project).unwrap();
    let repaired = cli(&f, &[&args[..], &["--fix-joins"]].concat());
    let flashes = rows(&repaired, "picture_flashes");
    assert_eq!(flashes.len(), 1, "{repaired}");
    assert_eq!(flashes[0]["reason"], "framing pop");
    assert_eq!(flashes[0]["kept_reason"], "the clip has keyframes or a transition");
    assert_eq!(repaired["fixed_picture_flashes"], json!([]), "{repaired}");
    assert_eq!(Project::load(&f.project).unwrap(), p);
}

#[test]
fn bf14_leaves_speech_continuous_source_and_longer_clips_alone() {
    let f = Fixture::new();
    let mut p = Project::load(&f.project).unwrap();
    let template = camera(&p).items[0].clone();
    let mut held = clip(&template, "held-picture-with-speech", 2260, 2340, 1850, 1.0);
    let Content::Video { speed, audio, .. } = &mut held.content else { unreachable!() };
    speed.source_end = Some(ms(1880));
    *audio = Some(Gain::UNITY);
    let spoken = f.path("spoken.aiff");
    let voice = f.path("spoken.wav");
    passed(Command::new("/usr/bin/say").args(["-v", "Samantha", "-o"]).arg(&spoken)
        .arg("Speech must stay.").output().unwrap());
    passed(Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-i"]).arg(&spoken)
        .args(["-ac", "1", "-ar", "48000", "-c:a", "pcm_f32le"]).arg(&voice).output().unwrap());
    let samples: Vec<f32> = hound::WavReader::open(&voice).unwrap().samples().map(Result::unwrap).collect();
    let (block, _) = samples.as_chunks::<3840>().0.iter()
        .map(|samples| samples.iter().map(|x| x * x).sum::<f32>()).enumerate()
        .max_by(|(_, a), (_, b)| a.total_cmp(b)).unwrap();
    p.media.insert("speech-source".into(), Media {
        name: "Speech".into(), path: voice,
        kind: MediaKind::Audio { duration: Time::of_sample(samples.len() as u64, 48_000) },
    });
    let mut speech = clip(&template, "speech", 2180, 2260, block as i64 * 80, 0.9);
    let Content::Video { audio_source, .. } = &mut speech.content else { unreachable!() };
    *audio_source = Some("speech-source".into());
    install(&f, &mut p, vec![
        clip(&template, "left", 0, 800, 0, 1.12),
        clip(&template, "continuous", 800, 880, 800, 1.0),
        clip(&template, "after", 880, 1280, 880, 1.12),
        clip(&template, "long", 1280, 1580, 1500, 1.0),
        clip(&template, "link", 1580, 1880, 900, 1.12),
        clip(&template, "cached-speech", 1880, 1960, 1740, 1.0),
        clip(&template, "punch", 1960, 2180, 1350, 1.12),
        speech,
        held,
        clip(&template, "next", 2340, 2700, 100, 1.12),
        clip(&template, "flash", 2700, 2744, 1600, 1.12),
        clip(&template, "last", 2744, 3300, 1200, 1.12),
    ]);
    let media = item(&p, "cached-speech").content.media().unwrap();
    f.write("library/demo.plastic/transcript.json", &json!([
        {"text":"quiet word","media":media,"start":1.88,"end":1.96,"src":[1.74,1.82]}
    ]).to_string());
    let report = cli(&f, &["verify", "$project", "--no-retakes"]);
    assert_eq!(rows(&report, "picture_flashes").iter().map(|row| row["item"].as_str().unwrap()).collect::<Vec<_>>(),
        ["punch", "flash"], "{report}");

    let repair = cli(&f, &["verify", "$project", "--no-retakes", "--fix-joins", "--from-time", "1.88", "--to-time", "2.32"]);
    let saved = Project::load(&f.project).unwrap();
    for id in ["speech", "cached-speech", "held-picture-with-speech"] {
        assert!(!rows(&repair, "fixed_picture_flashes").iter().any(|row| row["item"] == id), "{repair}");
        assert_eq!(item(&saved, id).content, item(&p, id).content);
    }
}

fn local_words(p: &Project) -> BTreeMap<String, (Time, Time)> {
    p.tracks.iter().flat_map(|track| &track.items).filter_map(|caption| {
        let Content::Caption { words, .. } = &caption.content else { return None };
        Some(words.iter().map(|word| {
            let start = caption.start + word.start;
            let end = caption.start + word.end;
            let graphic = p.tracks.iter().flat_map(|track| &track.items)
                .find(|i| matches!(i.content, Content::Code { .. }) && i.start <= start && end <= i.end).unwrap();
            let Content::Code { src_in, .. } = graphic.content else { unreachable!() };
            (word.text.clone(), (src_in + start - graphic.start, src_in + end - graphic.start))
        }))
    }).flatten().collect()
}

#[test]
fn bf14_ripple_preserves_graphic_local_words_and_undoes_once() {
    let f = Fixture::new();
    let mut p = fixture(&f);
    let mut graphics = camera(&p).clone();
    graphics.id = "graphics".into();
    let mut graphic = item(&p, "left").clone();
    graphic.id = "graphic".into();
    graphic.start = ms(650);
    graphic.end = ms(2300);
    graphic.content = Content::Code { media: "gfx".into(), src_in: ms(275), look: Default::default() };
    graphics.items = vec![graphic];
    p.media.insert("gfx".into(), Media {
        name: "Graphic".into(), path: Default::default(), kind: MediaKind::Code {
            source: std::fs::read_to_string(f.path("graphic.tsx")).unwrap(),
            width: p.canvas.width, height: p.canvas.height, assets: Default::default(),
        },
    });
    let mut captions = graphics.clone();
    captions.id = "captions".into();
    captions.kind = TrackKind::Caption;
    captions.items = [("one", 700), ("two", 900), ("three", 1800)].map(|(text, start)| Item {
        id: text.into(), name: text.into(), start: ms(start), end: ms(start + 75),
        content: Content::Caption {
            text: format!("{text}!"),
            style: CaptionStyle {
                preset: "classic".into(), position: None, transform: None, opacity: 1.0,
                segments: Vec::new(), highlight: "#ffffff".into(), overrides: Default::default(),
            },
            words: vec![Word { text: text.into(), start: ms(15), end: ms(50) }],
        },
        hidden: false, z_index: 0.0, unsupported: Default::default(),
    }).to_vec();
    p.tracks.insert(0, graphics);
    p.tracks.insert(0, captions);
    p.markers.push(Marker { id: "marker".into(), name: "Marker".into(), at: ms(2700) });
    p.save(&f.project).unwrap();
    let expected_words = BTreeMap::from([
        ("one".into(), (ms(340), ms(375))),
        ("two".into(), (ms(540), ms(575))),
        ("three".into(), (ms(1440), ms(1475))),
    ]);
    assert_eq!(local_words(&p), expected_words);

    let report = cli(&f, &["verify", "$project", "--no-retakes", "--fix-joins", "--from-time", "0.8", "--to-time", "2.49"]);
    let fixed = rows(&report, "fixed_picture_flashes");
    assert_eq!(fixed.iter().map(|row| (&row["item"], &row["ripple_seconds"])).collect::<Vec<_>>(),
        [(&json!("silent-a"), &json!(-0.08)), (&json!("silent-b"), &json!(-0.066))], "{report}");
    assert_eq!(fixed[1]["timeline_from"], 1.68);
    assert_eq!(report["ripple_seconds"], -0.146);
    assert!(rows(&report, "picture_flashes").is_empty(), "{report}");
    let saved = Project::load(&f.project).unwrap();
    assert_eq!(saved.duration(), p.duration() - ms(146));
    assert_eq!(saved.markers[0].at, ms(2554));
    assert_eq!(camera(&saved).items.iter().map(|item| item.id.as_str()).collect::<Vec<_>>(),
        ["left", "middle", "punch", "pop", "right"]);
    assert_eq!(item(&saved, "pop").content, item(&p, "pop").content);
    assert_eq!(saved.tracks[0].items.iter().map(|item| item.id.as_str()).collect::<Vec<_>>(), ["one", "two", "three"]);
    for id in ["one", "two", "three"] {
        assert_eq!(item(&saved, id).content, item(&p, id).content);
    }
    let gfx = &saved.tracks[1].items;
    assert_eq!(gfx.iter().map(|g| {
        let Content::Code { src_in, .. } = g.content else { unreachable!() };
        (g.start, g.end, src_in)
    }).collect::<Vec<_>>(), [
        (ms(650), ms(800), ms(275)), (ms(800), ms(1600), ms(505)), (ms(1600), ms(2154), ms(1371)),
    ]);
    assert_eq!(local_words(&saved), expected_words);
    cli(&f, &["undo", "$project"]);
    assert_eq!(Project::load(&f.project).unwrap(), p);
}

#[test]
fn bf14_framing_repair_copies_only_the_following_framing_without_rippling() {
    let f = Fixture::new();
    let mut expected = fixture(&f);
    let audio_path = f.path("room-tone.wav");
    passed(Command::new("ffmpeg").args([
        "-nostdin", "-v", "error", "-f", "lavfi", "-i",
        r"aevalsrc=sin(2*PI*1000*t)*if(lt(t\,1.235)\,0.007\,0.35):s=48000:d=3",
        "-c:a", "pcm_f32le",
    ]).arg(&audio_path).output().unwrap());
    expected.media.insert("room-tone".into(), Media {
        name: "Room tone".into(), path: audio_path, kind: MediaKind::Audio { duration: ms(3000) },
    });
    let pop = expected.tracks[0].items.iter_mut().find(|item| item.id == "pop").unwrap();
    let Content::Video { audio_source, .. } = &mut pop.content else { unreachable!() };
    *audio_source = Some("room-tone".into());
    let right = expected.tracks[0].items.iter_mut().find(|item| item.id == "right").unwrap();
    let Content::Video { look: right_look, .. } = &mut right.content else { unreachable!() };
    right_look.keyframes.push(KeyframeTrack {
        property: KeyProp::Scale, keyframes: vec![Keyframe { time: Time::ZERO, value: 1.18, ease: None }],
        ease_in_out: false,
        repeat: None,
    });
    expected.save(&f.project).unwrap();

    let following = item(&expected, "right").clone();
    let Content::Video { look: following_look, .. } = following.content else { unreachable!() };
    let pop = expected.tracks[0].items.iter_mut().find(|item| item.id == "pop").unwrap();
    let Content::Video { look, .. } = &mut pop.content else { unreachable!() };
    (look.transform, look.anchor, look.crop, look.radius_px) =
        (following_look.transform, following_look.anchor, following_look.crop, following_look.radius_px);
    look.transform.scale = 1.18;

    let report = cli(&f, &["verify", "$project", "--no-retakes", "--fix-joins", "--from-time", "2.5", "--to-time", "2.51"]);
    let fixed = rows(&report, "fixed_picture_flashes");
    assert_eq!(fixed.len(), 1, "{report}");
    assert_eq!(fixed[0]["item"], "pop");
    assert_eq!(fixed[0]["reason"], "framing pop");
    assert_eq!(fixed[0]["ripple_seconds"], 0.0);
    assert_eq!(report["ripple_seconds"], 0.0);
    assert!(rows(&report, "picture_flashes").is_empty(), "{report}");
    assert_eq!(Project::load(&f.project).unwrap(), expected);
}

#[test]
fn bf14_reports_a_flash_but_will_not_cut_overlapping_audio() {
    let f = Fixture::new();
    let mut p = fixture(&f);
    let mut audio_track = camera(&p).clone();
    let mut voice = item(&p, "left").clone();
    voice.id = "voice".into();
    voice.start = ms(700);
    voice.end = ms(1000);
    voice.content = Content::Audio {
        media: voice.content.media().unwrap().into(), src_in: ms(1940),
        gain: plastic_core::model::Gain::UNITY, speed: Default::default(),
    };
    audio_track.id = "voice-track".into();
    audio_track.kind = TrackKind::Audio;
    audio_track.items = vec![voice];
    p.tracks.push(audio_track);
    p.save(&f.project).unwrap();
    let report = cli(&f, &["verify", "$project", "--no-retakes", "--fix-joins", "--from-time", "0.8", "--to-time", "0.9"]);
    assert_eq!(rows(&report, "picture_flashes")[0]["item"], "silent-a", "{report}");
    assert_eq!(rows(&report, "picture_flashes")[0]["kept_reason"], "the ripple would cut another clip");
    assert!(rows(&report, "fixed_picture_flashes").is_empty());
    assert_eq!(Project::load(&f.project).unwrap(), p);
}

#[test]
fn bf14_keeps_adjacent_flashes_if_their_combined_cut_would_remove_a_graphic() {
    let f = Fixture::new();
    let mut p = fixture(&f);
    let template = item(&p, "middle").clone();
    p.tracks[0].items.splice(2..3, [
        clip(&template, "second", 880, 960, 1700, 1.0),
        clip(&template, "middle", 960, 1680, 380, 1.0),
    ]);
    let mut overlay = camera(&p).clone();
    overlay.id = "overlay".into();
    overlay.items = vec![Item {
        id: "title".into(), name: "Title".into(), start: ms(840), end: ms(920),
        content: Content::Text { text: "Keep".into(), style: TextStyle::default(), look: Default::default() },
        hidden: false, z_index: 0.0, unsupported: Default::default(),
    }];
    p.tracks.insert(0, overlay);
    p.save(&f.project).unwrap();
    let report = cli(&f, &["verify", "$project", "--no-retakes", "--fix-joins", "--from-time", "0.8", "--to-time", "1.75"]);
    let fixed = rows(&report, "fixed_picture_flashes");
    assert_eq!(fixed.len(), 1, "{report}");
    assert_eq!(fixed[0]["item"], "silent-b");
    assert_eq!(report["ripple_seconds"], -0.066);
    let remaining = rows(&report, "picture_flashes");
    assert_eq!(remaining.len(), 2, "{report}");
    for (row, id) in remaining.iter().zip(["silent-a", "second"]) {
        assert_eq!(row["item"], id);
        assert_eq!(row["kept_reason"], "the ripple would cut another clip");
    }
    let saved = Project::load(&f.project).unwrap();
    assert_eq!(item(&saved, "title"), item(&p, "title"));
    assert_eq!(item(&saved, "second"), item(&p, "second"));
}

#[test]
fn bf14_snaps_only_affected_graphic_tail_to_inset_to_fullscreen_cut() {
    let f = Fixture::new();
    let mut p = Project::load(&f.project).unwrap();
    p.canvas.fps = 30;
    let template = camera(&p).items[0].clone();
    install(&f, &mut p, vec![
        clip(&template, "inset-a", 0, 500, 0, 0.4),
        clip(&template, "flash-a", 500, 580, 1800, 0.4),
        clip(&template, "inset-b", 580, 1081, 950, 0.4),
        clip(&template, "full-a", 1081, 1500, 300, 1.0),
        clip(&template, "inset-c", 1500, 1850, 0, 0.4),
        clip(&template, "flash-b", 1850, 1930, 1500, 0.4),
        clip(&template, "inset-d", 1930, 2281, 950, 0.4),
        clip(&template, "full-b", 2281, 2850, 300, 1.0),
        clip(&template, "inset-e", 2850, 3350, 0, 0.4),
        clip(&template, "flash-c", 3350, 3430, 1500, 0.4),
        clip(&template, "inset-f", 3430, 3741, 950, 0.4),
        clip(&template, "larger-inset", 3741, 4250, 300, 0.8),
        clip(&template, "inset-g", 4250, 4750, 0, 0.4),
        clip(&template, "flash-d", 4750, 4830, 1500, 0.4),
        clip(&template, "inset-h", 4830, 5181, 950, 0.4),
        clip(&template, "pop-to-inset", 5181, 5261, 300, 1.0),
        clip(&template, "inset-i", 5261, 5800, 380, 0.4),
    ]);
    p.media.insert("gfx".into(), Media {
        name: "Graphic".into(), path: Default::default(), kind: MediaKind::Code {
            source: std::fs::read_to_string(f.path("graphic.tsx")).unwrap(),
            width: p.canvas.width, height: p.canvas.height, assets: Default::default(),
        },
    });
    let mut graphics = camera(&p).clone();
    graphics.id = "graphics".into();
    graphics.name = "Graphics".into();
    graphics.items = [
        ("graphic", 0, 1079), ("long-gap", 1500, 2247),
        ("not-fullscreen", 2850, 3739), ("pop-graphic", 4250, 5179),
    ].map(|(id, start, end)| Item {
        id: id.into(), name: id.into(), start: ms(start), end: ms(end),
        content: Content::Code { media: "gfx".into(), src_in: ms(275), look: Default::default() },
        hidden: false, z_index: 0.0, unsupported: Default::default(),
    }).to_vec();
    p.tracks.push(graphics);
    p.save(&f.project).unwrap();

    let report = cli(&f, &["verify", "$project", "--no-retakes", "--fix-joins", "--from-time", "0.5", "--to-time", "5.3"]);
    let saved = Project::load(&f.project).unwrap();
    let black = |prefix| rows(&report, "findings").iter().any(|finding| {
        finding["message"].as_str().is_some_and(|message| message.starts_with(prefix))
    });
    assert_eq!(item(&saved, "full-a").start, ms(1001));
    assert!(!black("black from 1.000s"), "a 30 fps frame fell in the 2 ms seam: {report}");
    let tail = item(&saved, "graphic~2");
    assert_eq!((tail.start, tail.end), (ms(500), ms(1001)));
    let Content::Code { src_in, .. } = tail.content else { panic!("graphic lost its code source") };
    assert_eq!(src_in, ms(855), "the snap must preserve the source clock");
    assert_eq!(item(&saved, "graphic").end, ms(500), "the left fragment still ends at the ripple");
    assert_eq!(item(&saved, "full-b").start, ms(2121), "{report}");
    assert_eq!(item(&saved, "long-gap~2").end, ms(2087), "34 ms exceeds one frame at 30 fps");
    assert!(black("black from 2.100s"), "{report}");
    assert_eq!(item(&saved, "larger-inset").start, ms(3501));
    assert_eq!(item(&saved, "not-fullscreen~2").end, ms(3499), "a larger inset is not full screen");
    assert!(rows(&report, "fixed_picture_flashes").iter().any(|row| {
        row["item"] == "pop-to-inset" && row["reason"] == "framing pop" && row["ripple_seconds"] == 0.0
    }), "{report}");
    assert_eq!(item(&saved, "pop-to-inset").start, ms(4861));
    assert_eq!(item(&saved, "pop-graphic~2").end, ms(4859), "snap must use the repaired framing");
    assert_eq!(report["ripple_seconds"], -0.32);
    assert_eq!(saved.duration(), p.duration() - ms(320));
}

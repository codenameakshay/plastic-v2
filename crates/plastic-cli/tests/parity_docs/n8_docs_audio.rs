use super::n2_audio_reuse::{fixture, read_pcm, tone};
use super::{Fixture, commands, doc, ffprobe, parse_json, passed, run, section};
use serde_json::Value;
use std::{fs, path::PathBuf, process::Command};

fn signal(f: &Fixture, name: &str, expression: &str) {
    let cmd = f.command();
    passed(run(
        Command::new("ffmpeg")
            .current_dir(&f.dir.0)
            .envs(cmd.get_envs().filter_map(|(k, v)| v.map(|v| (k, v))))
            .args([
                "-nostdin",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                expression,
                "-c:a",
                "pcm_f32le",
                name,
            ]),
        None,
    ));
}

pub(super) fn amplitude(samples: &[f32], hz: f64, from: f64, to: f64) -> f64 {
    let at = |s: f64| (s * 48000.0).round() as usize;
    let window = &samples[at(from)..at(to)];
    let (sin, cos) = window
        .iter()
        .enumerate()
        .fold((0.0, 0.0), |(sin, cos), (i, &x)| {
            let a = std::f64::consts::TAU * hz * i as f64 / 48000.0;
            (sin + f64::from(x) * a.sin(), cos + f64::from(x) * a.cos())
        });
    2.0 * sin.hypot(cos) / window.len() as f64
}

fn output(f: &Fixture, reply: &Value, label: &str) -> PathBuf {
    let files = reply["stems"].as_array().unwrap();
    let by_label: Vec<_> = files.iter().filter(|stem| stem["label"] == label).collect();
    assert_eq!(by_label.len(), 1, "{reply}");
    let id = by_label[0]["id"].as_str().unwrap();
    f.project
        .join(f.source()["project"]["media"][id]["path"].as_str().unwrap())
}

#[test]
fn n8_docs_audio_selects_split_vocals_and_cleaned_voice_by_label() {
    let f = Fixture::new();
    fixture(&f);
    signal(
        &f,
        "room-tone.wav",
        r"aevalsrc=0.11*sin(2*PI*26*t)+0.075*sin(2*PI*440*t):s=48000:d=7",
    );
    f.json(&[
        "media",
        "add",
        "$project",
        "room-tone.wav",
        "--id",
        "room-tone",
    ]);
    let saved = f.source();
    let original = &saved["project"]["tracks"];
    let body = doc(&f, "audio-reuse");
    let [split, clean] = commands(section(&body, "Split vocals or clean voice"));
    let offline = |example: super::Example<'_>| {
        let cli = f.command();
        parse_json(&passed(run(
            Command::new("/usr/bin/sandbox-exec")
                .current_dir(&f.dir.0)
                .envs(cli.get_envs().filter_map(|(k, v)| v.map(|v| (k, v))))
                .args(["-p", "(version 1) (allow default) (deny network*)"])
                .arg(cli.get_program())
                .args(example.args.iter().map(|arg| f.expand(arg))),
            None,
        )))
    };
    let separated = offline(split);
    assert_eq!(separated["clips_placed"], 0);
    assert_eq!(separated["stems"].as_array().unwrap().len(), 2);
    let vocals = read_pcm(&output(&f, &separated, "vocals"));
    let instrumental = read_pcm(&output(&f, &separated, "no_vocals"));
    assert_eq!((vocals.len(), instrumental.len()), (192_000, 192_000));
    let vocal_rms = (vocals.iter().map(|&s| f64::from(s).powi(2)).sum::<f64>()
        / vocals.len() as f64)
        .sqrt();
    assert!(vocal_rms > 0.008, "the vocals are not silent: {vocal_rms}");
    assert!(
        tone(&instrumental) > 0.03 && tone(&vocals) < 0.02,
        "the 110 Hz accompaniment belongs to no_vocals"
    );
    let cleaned = offline(clean);
    assert_eq!(cleaned["items_switched"], 0);
    let voice = read_pcm(&output(&f, &cleaned, "voice"));
    let residual = read_pcm(&output(&f, &cleaned, "no_voice"));
    assert_eq!((voice.len(), residual.len()), (192_000, 192_000));
    let input = read_pcm(&f.path("room-tone.wav"));
    assert!(amplitude(&voice, 26., 0.5, 3.5) < amplitude(&input, 26., 2.5, 5.5) * 0.3);
    assert!(amplitude(&voice, 440., 0.5, 3.5) > amplitude(&input, 440., 2.5, 5.5) * 0.65);
    assert!(amplitude(&residual, 26., 0.5, 3.5) > amplitude(&voice, 26., 0.5, 3.5) * 2.5);
    assert_eq!(
        &f.source()["project"]["tracks"],
        original,
        "ranged processing must not place or replace clips"
    );
}

#[test]
fn n8_docs_audio_fits_a_beat_aligned_loop_and_isolates_a_transition() {
    let f = Fixture::new();
    signal(
        &f,
        "bed.wav",
        r"aevalsrc=if(lt(mod(t\,0.5)\,0.09)\,0.22\,0.067)*sin(2*PI*220*t):s=48000:d=4",
    );
    signal(
        &f,
        "transition.wav",
        r"aevalsrc=if(between(t\,0.5\,0.74998)\,0.23*sin(2*PI*1360*t)\,0.25*sin(2*PI*1000*t)):s=48000:d=1",
    );
    signal(
        &f,
        "narration.wav",
        r"aevalsrc=0.17*sin(2*PI*690*t):s=48000:d=0.5",
    );
    for (file, id) in [
        ("bed.wav", "clean-bed"),
        ("transition.wav", "transition"),
        ("narration.wav", "narration"),
    ] {
        f.json(&["media", "add", "$project", file, "--id", id]);
    }
    let starting = r#"<timeline>
        <track id="captions" kind="caption"><caption id="subtitle" start={6} end={6.5} captionText="Keep my words" /></track>
        <track id="dialogue" kind="audio"><audio id="speech" src="narration" start={6} end={6.5} in={0} out={0.5} /></track>
        <track id="reference" kind="audio"><audio id="mixed" src="transition" start={1} end={2} in={0} out={1} /></track>
    </timeline>"#;
    f.write("starting.tsx", starting);
    assert_eq!(
        f.json(&["source", "apply", "$project", "starting.tsx"])["applied"],
        true
    );
    f.transcript();
    let transcript_path = f.project.join("transcript.json");
    let transcript = fs::read(&transcript_path).unwrap();
    let saved = f.source();
    let body = doc(&f, "audio-reuse");
    let [print] = commands(section(&body, "Place and fit"));
    let guide = section(&body, "Loop a bed and place a transition");
    let [apply, verify, preview] = commands(guide);
    print.redirect(&f);
    let tsx = fs::read_to_string(f.path("timeline.tsx")).unwrap();
    let loop_tracks = super::super::code_example(guide, "loop-and-sfx.tsx")
        .unwrap()
        .replace("music-id", "clean-bed");
    let (head, attrs) = tsx.split_once("id=\"mixed\"").unwrap();
    let (attrs, tail) = attrs.split_once("/>").unwrap();
    assert!(attrs.contains("volume={100}"));
    let tsx = format!(
        "{head}id=\"mixed\"{}/>{tail}",
        attrs.replace("volume={100}", "volume={0}")
    )
    .replace("</timeline>", &format!("{loop_tracks}\n</timeline>"));
    f.write("timeline.tsx", &tsx);
    assert_eq!(apply.json(&f)["applied"], true);
    assert_eq!(verify.json(&f)["ok"], true);
    assert_eq!(preview.json(&f)["out"], "loop-review.mp4");
    let output = f.path("loop-review.mp4");
    assert_eq!(ffprobe(&output)["format"]["duration"], "7.000000");
    let samples = read_pcm(&output);
    let measure = |hz: f64, from: f64, to: f64| amplitude(&samples, hz, from - 1.0, to - 1.0);
    let strong = measure(220., 2.02, 2.07);
    let weak = measure(220., 2.32, 2.37);
    assert!(
        strong > 0.055 && weak > 0.01 && strong > weak * 2.2,
        "beat/bed: {strong} vs {weak}"
    );
    for (from, expected) in [
        (4.52, strong),
        (4.80, weak),
        (4.91, weak),
        (5.02, strong),
        (7.52, strong),
    ] {
        let measured = measure(220., from, from + 0.05);
        assert!(
            (0.80..1.22).contains(&(measured / expected)),
            "loop beat or overlap gain at {from}: {measured} vs {expected}"
        );
    }
    assert!(
        measure(1360., 4.79, 4.9) > 0.16,
        "transition hit is audible at the cut"
    );
    for (from, to) in [(1.10, 1.8), (4.54, 4.70), (5.05, 5.30)] {
        assert!(
            measure(1360., from, to) < 0.006,
            "transition leaked outside its range"
        );
        assert!(
            measure(1000., from, to) < 0.006,
            "unwanted neighboring effect or mixed source leaked"
        );
    }
    assert!(
        measure(1000., 4.79, 4.90) < 0.006,
        "took the wrong source seconds for the transition"
    );
    assert!(
        measure(690., 6.15, 6.40) > 0.11,
        "kept the intended narration"
    );
    let after = f.source();
    for id in ["captions", "dialogue"] {
        let track = |v: &Value| {
            v["project"]["tracks"]
                .as_array()
                .unwrap()
                .iter()
                .find(|t| t["id"] == id)
                .unwrap()
                .clone()
        };
        assert_eq!(track(&after), track(&saved));
    }
    assert_eq!(fs::read(transcript_path).unwrap(), transcript);
}

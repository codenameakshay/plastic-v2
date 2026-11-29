use super::{Fixture, commands, doc, ffprobe, parse_json, passed, png_pixels, run, section};
use serde_json::Value;
use std::{fs, path::Path, process::Command};

pub(super) fn fixture(f: &Fixture) {
    let local = plastic_media::separate::root();
    assert!(
        plastic_media::separate::is_ready(),
        "install the local separator first"
    );
    let private = f.path("home/Library/Application Support/plastic/separation");
    fs::create_dir_all(private.parent().unwrap()).unwrap();
    passed(run(
        Command::new("/bin/cp")
            .args(["-c", "-R"])
            .arg(local)
            .arg(private),
        None,
    ));

    passed(run(
        Command::new("/usr/bin/say")
            .current_dir(&f.dir.0)
            .env("HOME", f.path("home"))
            .args([
                "-v",
                "Samantha",
                "-o",
                "voice.aiff",
                "Follow the river home. All the way down, across the fields, and home again.",
            ]),
        None,
    ));
    passed(run(
        Command::new("ffmpeg").current_dir(&f.dir.0).args([
            "-nostdin",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=blue:s=160x90:r=24:d=8",
            "-i",
            "voice.aiff",
            "-f",
            "lavfi",
            "-i",
            "aevalsrc=0.08*(gte(t\\,2)*lt(t\\,6)*sin(2*PI*110*t)+sin(2*PI*165*t)+sin(2*PI*262*t)):s=48000:d=8",
            "-filter_complex",
            "[1:a]volume=0.65,apad[speech];[speech][2:a]amix=inputs=2:normalize=0",
            "-t",
            "8",
            "-c:v",
            "libx264",
            "-threads",
            "1",
            "-c:a",
            "aac",
            "recording.mp4",
        ]),
        None,
    ));
    f.json(&[
        "media",
        "add",
        "$project",
        "recording.mp4",
        "--id",
        "recording",
    ]);
    f.write("fixture.tsx", r#"<timeline>
        <track id="picture"><clip id="mixed" src="recording" start={0} end={8} /></track>
        <track id="narration" kind="audio"><audio id="speech" src="./voice.aiff" start={0} end={0.5} /></track>
        <track id="subtitles" kind="caption"><caption id="subtitle" start={0} end={0.5} captionText="Follow the river" /></track>
    </timeline>"#);
    assert_eq!(
        f.json(&["source", "apply", "$project", "fixture.tsx"])["applied"],
        true
    );
    f.transcript();
}

pub(super) fn read_pcm(path: &Path) -> Vec<f32> {
    let output = run(
        Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-i"])
            .arg(path)
            .args([
                "-map", "0:a:0", "-ac", "1", "-ar", "48000", "-f", "f32le", "pipe:1",
            ]),
        None,
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let (samples, tail) = output.stdout.as_chunks::<4>();
    assert!(tail.is_empty());
    samples.iter().copied().map(f32::from_le_bytes).collect()
}

pub(super) fn tone(samples: &[f32]) -> f64 {
    let (s, c) = samples
        .iter()
        .enumerate()
        .fold((0.0, 0.0), |(s, c), (i, x)| {
            let a = std::f64::consts::TAU * 110.0 * i as f64 / 48000.0;
            (s + f64::from(*x) * a.sin(), c + f64::from(*x) * a.cos())
        });
    s.hypot(c) * 2.0 / samples.len() as f64
}

#[test]
fn n2_audio_reuse_compresses_a_copy_before_normalizing() {
    let f = Fixture::new();
    fixture(&f);
    let body = doc(&f, "audio-reuse");
    let [compress, normalize] = commands(section(&body, "Compress quiet speech"));
    let source = f.path("recording.mp4");
    let original = fs::read(&source).unwrap();
    let result = compress.json(&f);
    assert_eq!(result["items_switched"], 1, "{result}");
    let after = f.source();
    let mixed = &after["project"]["tracks"][0]["items"][0];
    assert_eq!(mixed["media"], "recording");
    assert_eq!(mixed["audio_source"], result["media"]);
    let id = result["media"].as_str().unwrap();
    let path = after["project"]["media"][id]["path"].as_str().unwrap();
    assert_eq!(ffprobe(&f.project.join(path))["format"]["format_name"], "wav");
    assert_eq!(fs::read(&source).unwrap(), original);
    normalize.json(&f);
    let stats = f.json(&["audio", "loudness", "$project"]);
    assert!(stats["true_peak_dbtp"].as_f64().is_some_and(|db| db <= -0.8), "{stats}");
}

#[test]
fn n2_audio_reuse_selects_and_places_a_zero_based_music_excerpt() {
    let f = Fixture::new();
    fixture(&f);
    let body = doc(&f, "audio-reuse");
    let [wave, measure, process] = commands(section(&body, "Choose the output"));
    let before = f.source();
    let transcript = fs::read(f.project.join("transcript.json")).unwrap();
    let result = wave.json(&f);
    assert_eq!(result["from"], 2.0, "{result}");
    assert_eq!(result["to"], 6.0, "{result}");
    let (_, _, pixels) = png_pixels(&fs::read(f.path("source.png")).unwrap());
    assert!(
        pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| **p == [120, 200, 255, 255])
            .count()
            > 900
    );
    assert!(
        measure.json(&f)["integrated_lufs"]
            .as_f64()
            .is_some_and(|v| (-32.0..-5.0).contains(&v))
    );
    assert_eq!(f.source(), before);

    let cli = f.command();
    let mut offline = Command::new("/usr/bin/sandbox-exec");
    offline
        .current_dir(&f.dir.0)
        .envs(cli.get_envs().filter_map(|(k, v)| v.map(|v| (k, v))))
        .args(["-p", "(version 1) (allow default) (deny network*)"])
        .arg(cli.get_program())
        .args(process.args.iter().map(|arg| f.expand(arg)));
    let result = parse_json(&passed(run(&mut offline, None)));
    assert_eq!(result["clips_placed"], 0);
    let stems = result["stems"].as_array().unwrap();
    assert_eq!(stems.len(), 2);
    let select = |label| {
        stems.iter().find(|stem| stem["label"] == label).unwrap()["id"]
            .as_str()
            .unwrap()
    };
    let saved = f.source();
    assert_eq!(saved["project"]["tracks"], before["project"]["tracks"]);
    let path = |id: &str| {
        f.project
            .join(saved["project"]["media"][id]["path"].as_str().unwrap())
    };
    let music = read_pcm(&path(select("music")));
    let dialogue = read_pcm(&path(select("no_music")));
    assert_eq!((music.len(), dialogue.len()), (192_000, 192_000));
    assert!(
        tone(&music) > 0.03 && tone(&dialogue) < 0.02,
        "selected the wrong stem"
    );
    for edge in [&music[..24_000], &music[168_000..]] {
        assert!(tone(edge) > 0.03, "took samples outside source seconds 2–6");
    }

    let guide = section(&body, "Place and fit");
    let [print] = commands(guide);
    let [apply, verify, measure, preview] = commands(section(&body, "Review the mix"));
    print.redirect(&f);
    let tsx = fs::read_to_string(f.path("timeline.tsx")).unwrap();
    let bed = super::super::code_example(guide, "music-bed.tsx")
        .unwrap()
        .replace("music-id", select("music"));
    let (before_clip, clip) = tsx.split_once("id=\"mixed\"").unwrap();
    let (attrs, after_clip) = clip.split_once("/>").unwrap();
    assert!(attrs.contains("volume={100}"), "{attrs}");
    let edited = format!(
        "{before_clip}id=\"mixed\"{}/>{after_clip}",
        attrs.replace("volume={100}", "volume={0}")
    )
    .replace("</timeline>", &format!("{bed}\n</timeline>"));
    f.write("timeline.tsx", &edited);
    assert_eq!(apply.json(&f)["applied"], true);
    let verified = verify.json(&f);
    assert_eq!(verified["ok"], true, "{verified}");
    let placed = f.source();
    let find = |source: &Value, id: &str| {
        source["project"]["tracks"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|t| t["items"].as_array().unwrap())
            .find(|item| item["id"] == id)
            .unwrap()
            .clone()
    };
    assert_eq!(find(&placed, "speech"), find(&before, "speech"));
    assert_eq!(find(&placed, "subtitle"), find(&before, "subtitle"));
    assert_eq!(
        fs::read(f.project.join("transcript.json")).unwrap(),
        transcript
    );
    let mixed = measure.json(&f);
    assert!(
        mixed["integrated_lufs"]
            .as_f64()
            .is_some_and(|v| (-50.0..-25.0).contains(&v)),
        "{mixed}"
    );
    assert_eq!(preview.json(&f)["out"], "reuse-review.mp4");
    let file = f.path("reuse-review.mp4");
    assert_eq!(ffprobe(&file)["format"]["duration"], "4.000000");
    let pcm = read_pcm(&file);
    let center = tone(&pcm[48_000..52_800]);
    assert!(
        (center / tone(&music) - 0.35).abs() < 0.12,
        "mixed bed gain: {center}"
    );
    for faded in [&pcm[..4800], &pcm[187_200..192_000]] {
        assert!(tone(faded) < center * 0.4, "bed did not fade");
    }
}

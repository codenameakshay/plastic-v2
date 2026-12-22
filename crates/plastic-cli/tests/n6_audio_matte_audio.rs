#[path = "../../../parity/contracts/support.rs"]
mod support;

use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};
use support::{Fixture, ffprobe, parse_json, passed, run};

fn ffmpeg(f: &Fixture, args: &[&str]) -> Vec<u8> {
    let output = run(
        Command::new("ffmpeg")
            .current_dir(&f.dir.0)
            .args(["-nostdin", "-v", "error"])
            .args(args),
        None,
    );
    assert!(
        output.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

fn wav(f: &Fixture, file: &Path) -> Vec<f32> {
    let pcm = ffmpeg(f, &["-i", file.to_str().unwrap(), "-f", "f32le", "-"]);
    let (frames, tail) = pcm.as_chunks::<4>();
    assert!(tail.is_empty());
    frames.iter().copied().map(f32::from_le_bytes).collect()
}

fn install_isolated_model(f: &Fixture) {
    assert!(
        plastic_media::separate::is_ready(),
        "install the local models first with `plastic audio separate --setup`"
    );
    let model = f.path("home/Library/Application Support/plastic/separation");
    fs::create_dir_all(model.parent().unwrap()).unwrap();
    passed(run(
        Command::new("/bin/cp")
            .args(["-c", "-R"])
            .arg(plastic_media::separate::root())
            .arg(model),
        None,
    ));
}

fn voice(f: &Fixture, name: &str, text: &str, seconds: u32) {
    passed(run(
        Command::new("/usr/bin/say")
            .args(["-v", name, "-o"])
            .arg(f.path("voice.aiff"))
            .arg(text)
            .env("HOME", f.path("home"))
            .env("TMPDIR", &f.dir.0),
        None,
    ));
    ffmpeg(
        f,
        &[
            "-i",
            "voice.aiff",
            "-af",
            &format!("volume=0.65,apad,atrim=end={seconds}"),
            "-ac",
            "2",
            "-ar",
            "48000",
            "dry.wav",
        ],
    );
}

fn offline(f: &Fixture, args: &[&str], stdin: Option<&str>) -> Value {
    let cli = f.command();
    let mut sandbox = Command::new("/usr/bin/sandbox-exec");
    sandbox
        .args(["-p", "(version 1) (allow default) (deny network*)"])
        .arg(cli.get_program())
        .args(args.iter().map(|arg| f.expand(arg)))
        .current_dir(&f.dir.0);
    for (k, v) in cli.get_envs() {
        match v {
            Some(v) => sandbox.env(k, v),
            None => sandbox.env_remove(k),
        };
    }
    sandbox.env("PLASTIC_MCP_TIMEOUT_SECS", "420");
    parse_json(&passed(run(&mut sandbox, stdin)))
}

#[test]
fn mcp_audio_and_matte_keep_existing_input_schemas() {
    let f = Fixture::new();
    let response = offline(
        &f,
        &["mcp"],
        Some("{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/list\"}\n"),
    );
    let tools = response["result"]["tools"].as_array().unwrap();
    for (name, mut expected) in [
        (
            "process_audio",
            json!({
                "required": ["project", "media", "workflow"],
                "properties": {
                    "project": {"type": "string"}, "media": {"type": "string"},
                    "workflow": {"type": "string", "enum": ["voice-cleanup", "remove-music", "split-vocals"]},
                    "deecho": {"type": "boolean"}, "from": {"type": "number"}, "to": {"type": "number"},
                    "place": {"type": "boolean"}, "replace": {"type": "boolean"}
                }
            }),
        ),
        (
            "matte_media",
            json!({
                "required": ["project", "media"],
                "properties": {
                    "project": {"type": "string"}, "media": {"type": "string"},
                    "from": {"type": "number"}, "to": {"type": "number"}, "out": {"type": "string"},
                    "cutout": {"type": "boolean"}, "fast": {"type": "boolean"},
                    "force": {"type": "boolean"}, "occlusion": {"type": "boolean"},
                    "subject": {"type": "string", "enum": ["person", "object"]}
                }
            }),
        ),
    ] {
        let mut schema =
            tools.iter().find(|tool| tool["name"] == name).unwrap()["inputSchema"].clone();
        for property in schema["properties"].as_object_mut().unwrap().values_mut() {
            property.as_object_mut().unwrap().remove("description");
        }
        expected["type"] = json!("object");
        assert_eq!(schema, expected, "{name}");
    }
}

fn stem_files(f: &Fixture, report: &Value, labels: [&str; 2], frames: u64) -> [PathBuf; 2] {
    let stems = report["stems"].as_array().unwrap();
    assert_eq!(stems.len(), 2, "{report}");
    assert_ne!(stems[0]["id"], stems[1]["id"]);
    let source = f.source();
    std::array::from_fn(|i| {
        assert_eq!(stems[i]["label"], labels[i]);
        let id = stems[i]["id"].as_str().unwrap();
        let saved = &source["project"]["media"][id];
        let path = f.project.join(saved["path"].as_str().unwrap());
        assert!(path.starts_with(f.project.join("media")));
        let info = ffprobe(&path);
        assert_eq!(info["format"]["format_name"], "wav");
        assert_eq!(info["streams"][0]["sample_rate"], "48000");
        assert_eq!(info["streams"][0]["channels"], 2);
        assert_eq!(info["streams"][0]["duration_ts"], frames);
        path
    })
}

fn mcp_process(f: &Fixture, arguments: Value) -> Value {
    let request = json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{
        "name":"process_audio","arguments":arguments
    }});
    let response = offline(f, &["mcp"], Some(&format!("{request}\n")));
    assert_eq!(response["result"]["isError"], false, "{response}");
    parse_json(response["result"]["content"][0]["text"].as_str().unwrap())
}

fn dot(a: &[f32], b: &[f32]) -> f64 {
    assert_eq!(a.len(), b.len());
    a.iter()
        .zip(b)
        .map(|(&x, &y)| f64::from(x) * f64::from(y))
        .sum()
}

#[test]
fn mcp_cleanup_reduces_noise_without_silencing_the_signal() {
    let f = Fixture::new();
    ffmpeg(
        &f,
        &[
            "-f",
            "lavfi",
            "-i",
            "aevalsrc=0.008*sin(2*PI*40*t)+0.24*sin(2*PI*460*t)*gte(t\\,1.25):s=48000:d=3",
            "-ac",
            "2",
            "noisy.wav",
        ],
    );
    f.json(&[
        "media",
        "add",
        "$project",
        "noisy.wav",
        "--copy",
        "--id",
        "noisy",
    ]);
    let before = f.source();
    let report = mcp_process(
        &f,
        json!({"project":f.project,"media":"noisy","workflow":"voice-cleanup","from":0.5,"to":2.5}),
    );
    let [clean, removed] =
        stem_files(&f, &report, ["voice", "no_voice"], 96_000).map(|file| wav(&f, &file));
    let noisy = wav(&f, &f.path("noisy.wav"));
    let excerpt = &noisy[48_000..240_000];
    const QUIET: usize = 48_000;
    const ACTIVE: usize = 100_000;
    let noise = dot(&excerpt[..QUIET], &excerpt[..QUIET]);
    let signal = dot(&excerpt[ACTIVE..], &excerpt[ACTIVE..]);
    assert!(noise > 0.0 && signal > 0.0);
    let cleanup = |voice: &[f32], residual: &[f32]| {
        dot(&voice[..QUIET], &voice[..QUIET]) / noise < 0.16
            && dot(&excerpt[..QUIET], &residual[..QUIET]) / noise > 0.6
            && dot(&voice[ACTIVE..], &excerpt[ACTIVE..]) / signal > 0.2
    };
    assert!(
        cleanup(&clean, &removed),
        "cleanup did not isolate the signal"
    );
    let silence = vec![0.0; excerpt.len()];
    let half_mix: Vec<_> = excerpt.iter().map(|&sample| sample * 0.5).collect();
    assert!(!cleanup(&removed, &clean), "accepted swapped stems");
    assert!(!cleanup(&half_mix, &half_mix), "accepted identical stems");
    assert!(!cleanup(&silence, excerpt), "accepted silence");
    assert!(
        !cleanup(excerpt, &silence),
        "accepted the unprocessed input"
    );
    assert!(
        excerpt
            .iter()
            .zip(&clean)
            .zip(&removed)
            .all(|((&input, &voice), &noise)| (input - voice - noise).abs() < 0.0001)
    );
    assert_eq!(f.source()["project"]["tracks"], before["project"]["tracks"]);
}

fn error(a: &[f32], b: &[f32]) -> f64 {
    assert_eq!(a.len(), b.len());
    a.iter()
        .zip(b)
        .map(|(&x, &y)| f64::from(x - y).powi(2))
        .sum()
}

#[test]
fn deecho_reduces_the_tail_and_imports_the_removed_signal() {
    let f = Fixture::new();
    install_isolated_model(&f);
    voice(
        &f,
        "Samantha",
        "Follow the river home, across the fields, and home again.",
        8,
    );
    ffmpeg(
        &f,
        &[
            "-i",
            "dry.wav",
            "-af",
            "aecho=0.8:0.7:180|330:0.4|0.25",
            "wet.wav",
        ],
    );
    f.json(&[
        "media",
        "add",
        "$project",
        "$dir/wet.wav",
        "--copy",
        "--id",
        "wet",
    ]);
    let before = f.source();
    let source = f.path("wet.wav");
    let original = fs::read(&source).unwrap();
    let report = offline(
        &f,
        &[
            "--json",
            "audio",
            "process",
            "$project",
            "wet",
            "--workflow",
            "voice-cleanup",
            "--deecho",
            "--from",
            "0.125",
            "--to",
            "7.125",
        ],
        None,
    );
    let [clean, removed] = stem_files(&f, &report, ["voice", "no_voice"], 336_000);
    let (clean, removed) = (wav(&f, &clean), wav(&f, &removed));
    let (dry, wet) = (wav(&f, &f.path("dry.wav")), wav(&f, &source));
    let excerpt = |v: &[f32]| v[12_000..684_000].to_vec();
    let (dry, wet) = (excerpt(&dry), excerpt(&wet));
    let last_voice = dry.iter().rposition(|x| x.abs() > 0.001).unwrap();
    let tail = last_voice + 960..last_voice + 28_800;
    let power = |v: &[f32]| dot(&v[tail.clone()], &v[tail.clone()]);
    let wet_tail = power(&wet);
    let wet_voice = dot(&dry, &wet);
    assert!(
        wet_tail > 0.01 && wet_voice > 0.0,
        "fixture must have both voice and echo"
    );
    let scores = |clean: &[f32], removed: &[f32]| {
        assert_eq!(clean.len(), wet.len());
        assert_eq!(removed.len(), wet.len());
        let voice_gain = dot(&dry, clean) / wet_voice;
        let reduction_db = 10.0 * (wet_tail * voice_gain.powi(2) / power(clean)).log10();
        let removed_echo = dot(&wet[tail.clone()], &removed[tail.clone()]) / wet_tail;
        (reduction_db, voice_gain, removed_echo)
    };
    let reconstructs = |clean: &[f32], removed: &[f32]| {
        wet.iter()
            .zip(clean)
            .zip(removed)
            .all(|((&w, &c), &r)| (w - c - r).abs() < 0.0001)
    };
    let deechoes = |(db, voice, echo)| db >= 2.0 && voice > 0.65 && echo > 0.3;
    let actual = scores(&clean, &removed);
    let (reduction_db, voice_gain, removed_echo) = actual;
    eprintln!(
        "deecho: {reduction_db:.2} dB less tail relative to direct voice; retained voice {voice_gain:.3}; removed echo projection {removed_echo:.3}"
    );
    assert!(deechoes(actual), "deecho signal scores: {actual:?}");
    assert!(reconstructs(&clean, &removed));
    let silent = vec![0.0; wet.len()];
    let half_mix: Vec<_> = wet.iter().map(|&sample| sample * 0.5).collect();
    for (name, wrong_clean, wrong_removed) in [
        ("swapped", &removed, &clean),
        ("identical", &half_mix, &half_mix),
        ("silent voice", &silent, &wet),
        ("copied voice", &wet, &silent),
    ] {
        assert!(reconstructs(wrong_clean, wrong_removed), "{name}");
        let (db, voice, echo) = scores(wrong_clean, wrong_removed);
        assert!(
            !deechoes((db, voice, echo)),
            "{name} passed the signal checks: {db:.2} dB, {voice:.3} voice, {echo:.3} echo"
        );
    }
    assert_eq!(f.source()["project"]["tracks"], before["project"]["tracks"]);
    assert_eq!(fs::read(source).unwrap(), original);
}

#[test]
fn mcp_separation_labels_real_vocal_and_music_wavs() {
    let f = Fixture::new();
    install_isolated_model(&f);
    ffmpeg(
        &f,
        &[
            "-f",
            "lavfi",
            "-i",
            "aevalsrc=0.08*(sin(2*PI*110*t)+sin(2*PI*164.81*t)+sin(2*PI*261.63*t))*(0.7+0.3*sin(2*PI*2*t)):s=48000:d=12",
            "-ac",
            "2",
            "bed.wav",
        ],
    );
    let bed = wav(&f, &f.path("bed.wav"));
    for (workflow, speaker, labels) in [
        ("remove-music", "Samantha", ["no_music", "music"]),
        ("split-vocals", "Good News", ["vocals", "no_vocals"]),
    ] {
        voice(
            &f,
            speaker,
            "Follow the river home. All the way down, across the fields, and home again.",
            12,
        );
        let mix = format!("{workflow}.wav");
        ffmpeg(
            &f,
            &[
                "-i",
                "dry.wav",
                "-i",
                "bed.wav",
                "-filter_complex",
                "amix=inputs=2:normalize=0",
                &mix,
            ],
        );
        f.json(&["media", "add", "$project", &mix, "--copy", "--id", workflow]);
        let before = f.source();
        let report = mcp_process(
            &f,
            json!({"project":f.project,"media":workflow,"workflow":workflow}),
        );
        let [vocals, accompaniment] =
            stem_files(&f, &report, labels, 576_000).map(|file| wav(&f, &file));
        let dry = wav(&f, &f.path("dry.wav"));
        let mix = wav(&f, &f.path(&mix));
        let voice_in_mix_error = error(&mix, &dry);
        let bed_in_mix_error = error(&mix, &bed);
        let voice_power = dot(&dry, &dry);
        let bed_power = dot(&bed, &bed);
        assert!(voice_power > 0.0 && bed_power > 0.0);
        assert!(voice_in_mix_error > 0.0 && bed_in_mix_error > 0.0);
        let scores = |vocal: &[f32], instrumental: &[f32]| {
            (
                error(vocal, &dry) / voice_in_mix_error,
                error(instrumental, &bed) / bed_in_mix_error,
                dot(&dry, vocal) / voice_power,
                dot(&bed, instrumental) / bed_power,
            )
        };
        let separates = |(voice_error, bed_error, voice_gain, bed_gain)| {
            voice_error < 0.42 && bed_error < 0.42 && voice_gain > 0.55 && bed_gain > 0.55
        };
        let actual = scores(&vocals, &accompaniment);
        let (voice_error, bed_error, _, _) = actual;
        eprintln!("{workflow}: relative error power voice {voice_error:.3}, bed {bed_error:.3}");
        assert!(vocals != accompaniment, "{workflow}: stems are identical");
        assert!(separates(actual), "{workflow}: stem scores {actual:?}");
        let silence = vec![0.0; mix.len()];
        let half_mix: Vec<_> = mix.iter().map(|&sample| sample * 0.5).collect();
        for (name, wrong_vocal, wrong_bed) in [
            ("swapped", &accompaniment, &vocals),
            ("identical", &half_mix, &half_mix),
            ("silent vocal", &silence, &accompaniment),
            ("silent bed", &vocals, &silence),
            ("copied vocal", &mix, &accompaniment),
            ("copied bed", &vocals, &mix),
        ] {
            let rejected = scores(wrong_vocal, wrong_bed);
            assert!(
                !separates(rejected),
                "{workflow}: {name} passed: {rejected:?}"
            );
        }
        let mut after = f.source();
        for stem in report["stems"].as_array().unwrap() {
            after["project"]["media"]
                .as_object_mut()
                .unwrap()
                .remove(stem["id"].as_str().unwrap())
                .unwrap();
        }
        assert_eq!(
            after["project"], before["project"],
            "stem imports must not change the original project"
        );
        fs::rename(
            f.path("dry.wav"),
            f.path(format!("{workflow}-dry.wav").as_str()),
        )
        .unwrap();
        fs::rename(
            f.path("voice.aiff"),
            f.path(format!("{workflow}-voice.aiff").as_str()),
        )
        .unwrap();
    }
}

#[path = "../../../parity/contracts/support.rs"]
mod support;

use serde_json::{Value, json};
use std::{fs, net::TcpListener, os::unix::fs::PermissionsExt, path::Path, process::Command};
use support::{Fixture, ffprobe, parse_json, passed, run};

const DENY_NETWORK: &str = "(version 1) (allow default) (deny network*)";

fn ffmpeg(args: &[&str]) -> Vec<u8> {
    let out = run(
        Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error"])
            .args(args),
        None,
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    out.stdout
}

fn samples(file: &Path, from: &str, seconds: &str) -> Vec<f32> {
    let bytes = ffmpeg(&[
        "-ss",
        from,
        "-i",
        file.to_str().unwrap(),
        "-map",
        "0:a:0",
        "-t",
        seconds,
        "-ac",
        "2",
        "-ar",
        "48000",
        "-f",
        "f32le",
        "-",
    ]);
    let (samples, tail) = bytes.as_chunks::<4>();
    assert!(tail.is_empty(), "incomplete f32 PCM sample");
    samples.iter().copied().map(f32::from_le_bytes).collect()
}

fn rms(v: impl Iterator<Item = f32>, count: usize) -> f64 {
    (v.map(|x| f64::from(x).powi(2)).sum::<f64>() / count as f64).sqrt()
}

fn offline(f: &Fixture, args: &[&str]) -> Value {
    let cli = f.command();
    let mut sandbox = Command::new("/usr/bin/sandbox-exec");
    sandbox
        .args(["-p", DENY_NETWORK])
        .arg(cli.get_program())
        .arg("--json")
        .args(args.iter().map(|a| f.expand(a)))
        .current_dir(cli.get_current_dir().unwrap());
    for (name, value) in cli.get_envs() {
        match value {
            Some(value) => sandbox.env(name, value),
            None => sandbox.env_remove(name),
        };
    }
    parse_json(&passed(run(&mut sandbox, None)))
}

#[test]
fn audio_workflows_run_with_network_disabled() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port().to_string();
    let nc = ["/usr/bin/nc", "-z", "-w", "2", "127.0.0.1", &port];
    passed(run(Command::new(nc[0]).args(&nc[1..]), None));
    let denied = run(
        Command::new("/usr/bin/sandbox-exec")
            .args(["-p", DENY_NETWORK])
            .args(nc),
        None,
    );
    assert!(!denied.status.success(), "network sandbox allowed loopback");
    let f = Fixture::new();
    f.speech();
    let recognize = || {
        offline(
            &f,
            &[
                "audio",
                "transcribe",
                "$project",
                "speech",
                "--language",
                "en",
                "--format",
                "json",
            ],
        )
    };
    let first = recognize();
    assert_eq!(first["cached"], false);
    let words = first["words"].as_array().unwrap();
    assert!(
        words
            .iter()
            .any(|word| word["text"].as_str().unwrap().contains("fox")),
        "{first}"
    );
    assert!(
        words
            .iter()
            .all(|word| word["end"].as_f64() > word["start"].as_f64())
    );
    let cached = recognize();
    assert_eq!(cached["cached"], true);
    assert_eq!(cached["words"], first["words"]);
    let captions = offline(
        &f,
        &[
            "audio",
            "captions",
            "$project",
            "--language",
            "en",
            "--words",
            "5",
            "--apply",
        ],
    );
    assert_eq!(captions["applied"], true);
    assert!(f.tsx().contains("quick brown fox"));
    let measure = offline(&f, &["audio", "loudness", "$project", "speech"]);
    assert!(
        (-45.0..-3.0).contains(&measure["integrated_lufs"].as_f64().unwrap()),
        "{measure}"
    );
    let before = f.source();
    let history = f.json(&["history", "$project"]);
    let transcript = fs::read(f.project.join("transcript.json")).unwrap();
    let result = offline(
        &f,
        &[
            "audio",
            "process",
            "$project",
            "speech",
            "--workflow",
            "voice-cleanup",
        ],
    );
    assert_eq!(fs::read(f.project.join("transcript.json")).unwrap(), transcript);
    assert_paired_save_and_undo(&f, &result, before, &history);
    assert_eq!(fs::read(f.project.join("transcript.json")).unwrap(), transcript);
}

fn assert_paired_save_and_undo(f: &Fixture, result: &Value, before: Value, history: &Value) {
    let current = f.source();
    let mut after = current["project"].clone();
    let assets = after["media"].as_object_mut().unwrap();
    let stems = result["stems"].as_array().unwrap();
    assert_eq!(stems.len(), 2, "{result}");
    let files: Vec<_> = stems
        .iter()
        .map(|stem| {
            let id = stem["id"].as_str().unwrap();
            let asset = assets.remove(id).expect("imported stem");
            assert_eq!(asset["type"], "audio");
            let path = f.project.join(asset["path"].as_str().unwrap());
            assert_eq!(path.extension().unwrap(), "wav");
            let bytes = fs::read(&path).unwrap();
            assert!(!bytes.is_empty());
            (path, bytes)
        })
        .collect();
    assert_eq!(after, before["project"], "import changed existing project state");
    // A stem import changes only the media list, so timeline history (PR #68) does not list it.
    let after_history = f.json(&["history", "$project"]);
    assert_eq!(after_history["revisions"], history["revisions"]);
    // Undo the timeline edit made after the import; the stems stay.
    let mut edited = current.clone();
    edited["project"]["markers"] =
        serde_json::json!([{"id":"review-stems","at":"0.5s","name":"Review stems"}]);
    f.write("edited.json", &edited.to_string());
    f.json(&["source", "apply", "$project", "edited.json"]);
    assert_eq!(f.source()["project"]["markers"][0]["id"], "review-stems");
    f.json(&["undo", "$project"]);
    let mut restored = f.source()["project"].clone();
    assert_eq!(restored["media"], current["project"]["media"]);
    restored["media"] = before["project"]["media"].clone();
    assert_eq!(restored, before["project"]);
    for (path, bytes) in files {
        assert_eq!(fs::read(path).unwrap(), bytes);
    }
}

fn paired_media(
    f: &Fixture,
    result: &Value,
    labels: [&str; 2],
    frames: u64,
) -> [std::path::PathBuf; 2] {
    let entries = result["stems"].as_array().expect("paired stem result");
    assert_eq!(entries.len(), 2, "{result}");
    assert_ne!(entries[0]["id"], entries[1]["id"]);
    let saved = f.source();
    labels.map(|label| {
        let id = entries
            .iter()
            .find(|item| item["label"] == label)
            .unwrap_or_else(|| panic!("missing {label}: {result}"))
            .get("id")
            .unwrap()
            .as_str()
            .unwrap();
        let asset = &saved["project"]["media"][id];
        assert_eq!(asset["type"], "audio", "{asset}");
        let file = f.project.join(asset["path"].as_str().unwrap());
        assert_eq!(file.extension().unwrap(), "wav");
        let probe = ffprobe(&file);
        let streams = probe["streams"].as_array().unwrap();
        assert_eq!(streams.len(), 1, "{probe}");
        assert_eq!(streams[0]["sample_rate"], "48000");
        assert_eq!(streams[0]["channels"], 2);
        assert_eq!(streams[0]["duration_ts"], frames, "{probe}");
        file
    })
}

#[test]
fn cleanup_imports_paired_excerpt_without_touching_tracks_or_source() {
    let f = Fixture::new();
    let file = f.path("noisy.wav");
    ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "aevalsrc=0.008*sin(2*PI*40*t)+0.24*sin(2*PI*460*t)*gte(t\\,1.25):s=48000:d=3",
        "-c:a",
        "pcm_s16le",
        file.to_str().unwrap(),
    ]);
    let before = f.source();
    let history = f.json(&["history", "$project"]);
    let original = fs::read(&file).unwrap();
    let result = f.json(&[
        "audio",
        "process",
        "$project",
        "$dir/noisy.wav",
        "--workflow",
        "voice-cleanup",
        "--from",
        "0.5",
        "--to",
        "2.5",
    ]);
    let [voice, noise] = paired_media(&f, &result, ["voice", "no_voice"], 96_000);
    assert_eq!(result["items_switched"], 0);
    let (input, voice, noise) = (
        samples(&file, "0.5", "2"),
        samples(&voice, "0", "2"),
        samples(&noise, "0", "2"),
    );
    assert_eq!(
        (input.len(), voice.len(), noise.len()),
        (192_000, 192_000, 192_000)
    );
    let residual = rms(
        input
            .iter()
            .zip(&voice)
            .zip(&noise)
            .map(|((a, b), c)| a - b - c),
        input.len(),
    );
    assert!(
        residual < 0.0001,
        "stem pair reconstruction error: {residual}"
    );
    let quiet = 48_000;
    let original_bed = rms(input[..quiet].iter().copied(), quiet);
    let cleaned_bed = rms(voice[..quiet].iter().copied(), quiet);
    assert!(
        cleaned_bed < original_bed * 0.4,
        "{cleaned_bed} vs {original_bed}"
    );
    assert!(rms(voice[100_000..].iter().copied(), voice.len() - 100_000) > 0.025);
    assert_eq!(fs::read(&file).unwrap(), original);
    assert_paired_save_and_undo(&f, &result, before, &history);
}

#[test]
fn cleanup_rejects_excerpt_after_audio_ends_without_importing_empty_stems() {
    let f = Fixture::new();
    let clip = f.path("short-audio.mp4");
    ffmpeg(&[
        "-f", "lavfi", "-i", "color=size=32x32:duration=2",
        "-f", "lavfi", "-i", "sine=duration=0.5",
        "-c:v", "libx264", "-c:a", "aac", clip.to_str().unwrap(),
    ]);
    assert_no_import_on_failure(
        &f,
        &["$dir/short-audio.mp4", "--from", "1.25", "--to", "1.75"],
        None,
        || {},
        || {},
    );
}

#[test]
fn failed_paired_save_leaves_no_stem_files_or_history_entry() {
    let f = Fixture::new();
    let lock = f.project.join(".project.lock");
    let permissions = fs::metadata(&lock).unwrap().permissions();
    assert_no_import_on_failure(
        &f,
        &["source"],
        Some("save audio process source project"),
        || fs::set_permissions(&lock, fs::Permissions::from_mode(0o444)).unwrap(),
        || fs::set_permissions(&lock, permissions).unwrap(),
    );
}

#[test]
fn failed_history_prune_keeps_both_already_committed_stem_files() {
    let f = Fixture::new();
    let before = f.source();
    let history = f.project.join(".revs");
    // Force the retention cleanup to fail after the new revision lands.
    fs::create_dir(history.join("0.json")).unwrap();
    for n in 2..=50 {
        fs::write(history.join(format!("{n}.json")), b"").unwrap();
    }
    let output = f.output(
        &["--json", "audio", "process", "$project", "source", "--workflow", "voice-cleanup"],
        None,
    );
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let after = f.source();
    for id in ["source-clean", "source-no-voice"] {
        let path = after["project"]["media"][id]["path"].as_str().unwrap();
        assert!(f.project.join(path).is_file(), "saved stem {id} lost its WAV");
    }
    assert_eq!(after["project"]["tracks"], before["project"]["tracks"]);
    assert!(String::from_utf8_lossy(&output.stderr).contains("the stems were saved"));
    fs::rename(history.join("0.json"), f.path("blocked-prune")).unwrap();
    // Undo restores the timeline and keeps current media records (PR #57), so the stems stay usable.
    f.json(&["undo", "$project"]);
    let undone = f.source();
    assert_eq!(undone["project"]["tracks"], before["project"]["tracks"]);
    for id in ["source-clean", "source-no-voice"] {
        let path = undone["project"]["media"][id]["path"].as_str().unwrap();
        assert!(f.project.join(path).is_file(), "undo lost stem {id}");
    }
}

fn assert_no_import_on_failure(
    f: &Fixture,
    input_args: &[&str],
    error: Option<&str>,
    block_save: impl FnOnce(),
    allow_save: impl FnOnce(),
) {
    f.transcript();
    let project = f.project.join("project.json");
    let transcript = f.project.join("transcript.json");
    let before = fs::read(&project).unwrap();
    let words = fs::read(&transcript).unwrap();
    let history = f.json(&["history", "$project"]);
    let files = || {
        let media = f.project.join("media");
        if !media.exists() {
            return vec![];
        }
        let mut files: Vec<_> = fs::read_dir(media).unwrap()
            .map(|entry| entry.unwrap().file_name()).collect();
        files.sort();
        files
    };
    let before_files = files();
    let mut args = vec!["--json", "audio", "process", "$project", "--workflow", "voice-cleanup"];
    args.extend_from_slice(input_args);
    block_save();
    let output = f.output(&args, None);
    allow_save();
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    if let Some(error) = error {
        assert!(String::from_utf8_lossy(&output.stderr).contains(error), "{output:?}");
    }
    assert_eq!(fs::read(project).unwrap(), before);
    assert_eq!(fs::read(transcript).unwrap(), words);
    assert_eq!(f.json(&["history", "$project"]), history);
    assert_eq!(files(), before_files);
}

fn model_separates_audio(voice: &str, workflow: &str, labels: [&str; 2]) {
    let f = Fixture::new();
    let local = plastic_media::separate::root();
    assert!(
        plastic_media::separate::is_ready(),
        "run plastic audio separate --setup before this contract"
    );
    let model = f.path("home/Library/Application Support/plastic/separation");
    fs::create_dir_all(model.parent().unwrap()).unwrap();
    // The separator is allowed to write its own cache, never the user's.
    passed(run(
        Command::new("/bin/cp")
            .args(["-c", "-R"])
            .arg(local)
            .arg(model),
        None,
    ));
    let spoken = f.path("voice.aiff");
    passed(run(
        Command::new("/usr/bin/say")
            .args(["-v", voice, "-o"])
            .arg(&spoken)
            .arg("Follow the river home. All the way down, across the fields, and home again.")
            .env("HOME", f.path("home"))
            .env("TMPDIR", &f.dir.0),
        None,
    ));
    let (dry, bed, mixed) = (f.path("dry.wav"), f.path("bed.wav"), f.path("mixed.wav"));
    ffmpeg(&[
        "-i",
        spoken.to_str().unwrap(),
        "-af",
        "volume=0.65,apad,atrim=end=12",
        "-ac",
        "2",
        "-ar",
        "48000",
        dry.to_str().unwrap(),
    ]);
    ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "aevalsrc=0.08*(sin(2*PI*110*t)+sin(2*PI*164.81*t)+sin(2*PI*261.63*t))*(0.7+0.3*sin(2*PI*2*t)):s=48000:d=12",
        "-ac",
        "2",
        bed.to_str().unwrap(),
    ]);
    ffmpeg(&[
        "-i",
        dry.to_str().unwrap(),
        "-i",
        bed.to_str().unwrap(),
        "-filter_complex",
        "amix=inputs=2:normalize=0",
        mixed.to_str().unwrap(),
    ]);
    f.transcript();
    f.json(&["audio", "captions", "$project", "--apply"]);
    f.json(&["media", "add", "$project", "$dir/mixed.wav", "--id", "mixed"]);
    let before = f.source();
    let history = f.json(&["history", "$project"]);
    let transcript = fs::read(f.project.join("transcript.json")).unwrap();
    let original = fs::read(&mixed).unwrap();
    let output = offline(
        &f,
        &[
            "audio",
            "process",
            "$project",
            "mixed",
            "--workflow",
            workflow,
        ],
    );
    let [voice_out, music_out] = paired_media(&f, &output, labels, 576_000);
    let [dry, bed, mix, isolated, background] =
        [&dry, &bed, &mixed, &voice_out, &music_out].map(|file| samples(file, "0", "12"));
    assert!(
        [&dry, &bed, &mix, &isolated, &background]
            .into_iter()
            .all(|wave| wave.len() == 1_152_000)
    );
    let error = |a: &[f32], b: &[f32]| rms(a.iter().zip(b).map(|(x, y)| x - y), a.len());
    let voice_error = error(&isolated, &dry) / error(&mix, &dry);
    let bed_error = error(&background, &bed) / error(&mix, &bed);
    let gain = |source: &[f32], stem: &[f32]| {
        source
            .iter()
            .zip(stem)
            .map(|(a, b)| f64::from(a * b))
            .sum::<f64>()
            / source.iter().map(|a| f64::from(a * a)).sum::<f64>()
    };
    eprintln!("{workflow}: relative error voice={voice_error:.3} bed={bed_error:.3}");
    assert!(
        voice_error < 0.65 && bed_error < 0.65,
        "stems did not beat the original mix"
    );
    assert!(
        gain(&dry, &isolated) > 0.55 && gain(&bed, &background) > 0.55,
        "a stem dropped its target signal"
    );
    assert_eq!(fs::read(&mixed).unwrap(), original);
    assert_eq!(fs::read(f.project.join("transcript.json")).unwrap(), transcript);
    assert_paired_save_and_undo(&f, &output, before, &history);
    assert_eq!(fs::read(f.project.join("transcript.json")).unwrap(), transcript);
}

#[test]
fn remove_music_separates_dialogue_and_bed() {
    model_separates_audio("Samantha", "remove-music", ["no_music", "music"]);
}

#[test]
fn split_vocals_separates_singing_and_accompaniment() {
    model_separates_audio("Good News", "split-vocals", ["vocals", "no_vocals"]);
}

#[test]
fn generated_captions_can_be_restyled_and_retimed() {
    let f = Fixture::new();
    f.transcript();
    let applied = f.json(&["audio", "captions", "$project", "--words", "2", "--apply"]);
    assert_eq!(applied["caption_lines"], 2);
    assert_eq!(applied["preset"], "classic-v2");
    fn first_caption(project: &Value) -> &Value {
        &project["project"]["tracks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|track| track["kind"] == "caption")
            .unwrap()["items"][0]
    }
    let before = f.source();
    let caption = first_caption(&before);
    assert_eq!(caption["text"], "Parity proof");
    assert_eq!(caption["style"]["preset"], "classic-v2");
    assert_eq!(caption["words"][1]["start"], 176_400_000);
    let tsx = f.json(&["source", "print", "$project", "--tsx"]);
    let text = tsx["source"].as_str().unwrap();
    let caption_text = r#"captionText="Parity proof""#;
    assert!(text.contains(caption_text), "{text}");
    f.write(
        "restyle.tsx",
        &text.replacen(
            caption_text,
            &format!("{caption_text} captionFontSize={{91}}"),
            1,
        ),
    );
    let result = f.json(&[
        "source",
        "apply",
        "$project",
        "restyle.tsx",
        "--expect-rev",
        tsx["revision"].as_str().unwrap(),
    ]);
    assert_eq!(result["applied"], true);
    let styled = f.source();
    assert_eq!(first_caption(&styled)["words"], caption["words"]);
    assert_eq!(
        first_caption(&styled)["style"]["overrides"]["font_size"].as_f64(),
        Some(91.0)
    );
    let tsx = f.json(&["source", "print", "$project", "--tsx"]);
    let text = tsx["source"].as_str().unwrap();
    let timings = text
        .lines()
        .find_map(|line| {
            let literal = line
                .trim()
                .strip_prefix("captionWordTimings={")?
                .strip_suffix('}')?;
            literal.contains("\"proof\"").then_some(literal)
        })
        .expect("timed proof word");
    let mut words: Value = serde_json::from_str(timings).unwrap();
    assert_eq!(
        words[1],
        json!({"word": "proof", "start": 0.75, "end": 1.0})
    );
    words[1]["start"] = json!(0.8125);
    words[1]["end"] = json!(0.9375);
    f.write("retime.tsx", &text.replacen(timings, &words.to_string(), 1));
    let revision = tsx["revision"].as_str().unwrap();
    let result = f.json(&[
        "source",
        "apply",
        "$project",
        "retime.tsx",
        "--expect-rev",
        revision,
    ]);
    assert_eq!(result["applied"], true, "{result}");
    let after = f.source();
    let caption = first_caption(&after);
    assert_eq!(caption["words"][1]["start"], 220_500_000);
    assert_eq!(caption["words"][1]["end"], 308_700_000);
    assert_eq!(caption["words"][1]["text"], "proof");
    assert_eq!(caption["words"][0], first_caption(&styled)["words"][0]);
}

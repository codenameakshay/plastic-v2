use super::n2_audio_reuse::read_pcm;
use super::n8_docs_audio::amplitude;
use super::{Example, Fixture, commands, doc, ffprobe, parse_json, passed, run, section};
use plastic_core::model::Project;
use serde_json::Value;
use std::os::unix::fs::symlink;
use std::path::PathBuf;
use std::process::Command;

fn offline(f: &Fixture) -> Command {
    let cli = f.command();
    let mut cmd = Command::new("/usr/bin/sandbox-exec");
    cmd.current_dir(&f.dir.0)
        .envs(cli.get_envs().filter_map(|(k, v)| v.map(|v| (k, v))))
        .args(["-p", "(version 1) (allow default) (deny network*)"]);
    cmd
}

fn example(f: &Fixture, e: &Example<'_>) -> Value {
    parse_json(&passed(run(
        offline(f)
            .arg(f.command().get_program())
            .args(e.args.iter().map(|arg| f.expand(arg))),
        None,
    )))
}

fn audio_guide(f: &Fixture) -> String {
    match std::env::var_os("N10_DOCS_MUTANT_AUDIO_GUIDE") {
        Some(path) => std::fs::read_to_string(path).unwrap(),
        None => doc(f, "audio-reuse"),
    }
}

fn mutate(name: &str) -> bool {
    std::env::var("N10_DOCS_AUDIO_MUTATION").as_deref() == Ok(name)
}

fn media(f: &Fixture, file: &str, id: &str) {
    f.json(&["media", "add", "$project", file, "--id", id]);
}

fn ffmpeg(f: &Fixture, args: &[&str]) {
    passed(run(
        offline(f)
            .args(["ffmpeg", "-nostdin", "-v", "error", "-threads", "1"])
            .args(args),
        None,
    ));
}

fn say(f: &Fixture, voice: &str, file: &str, text: &str) {
    let cmd = f.command();
    passed(run(
        Command::new("/usr/bin/say")
            .current_dir(&f.dir.0)
            .envs(cmd.get_envs().filter_map(|(k, v)| v.map(|v| (k, v))))
            .args(["-v", voice, "-r", "150", "-o", file, text]),
        None,
    ));
}

fn stem(f: &Fixture, result: &Value, label: &str) -> (String, PathBuf) {
    let [id] = result["stems"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|entry| entry["label"] == label)
        .map(|entry| entry["id"].as_str().unwrap())
        .collect::<Vec<_>>()
        .try_into()
        .unwrap_or_else(|_| panic!("expected one {label}: {result}"));
    let path = f
        .project
        .join(f.source()["project"]["media"][id]["path"].as_str().unwrap());
    (id.into(), path)
}

#[test]
fn n10_docs_sung_stems_start_at_the_selected_source_time_and_place_full_source() {
    let f = Fixture::new();
    assert!(
        plastic_media::separate::is_ready(),
        "install the local separator before running"
    );
    let local = plastic_media::separate::root();
    let private = f.path("home/Library/Application Support/plastic/separation");
    std::fs::create_dir_all(private.parent().unwrap()).unwrap();
    passed(run(
        offline(&f)
            .args(["/bin/cp", "-c", "-R"])
            .arg(local)
            .arg(private),
        None,
    ));
    say(
        &f,
        "Good News",
        "sung.aiff",
        "Carry me over the hills and sing with me all the way home.",
    );
    ffmpeg(
        &f,
        &[
            "-i",
            "sung.aiff",
            "-af",
            "aresample=48000,volume=0.75,adelay=1750,apad",
            "-t",
            "8",
            "-c:a",
            "pcm_f32le",
            "sung.wav",
        ],
    );
    ffmpeg(
        &f,
        &[
            "-f",
            "lavfi",
            "-i",
            r"aevalsrc=(0.025+0.11*between(t\,2.35\,3.20)+0.11*between(t\,4.65\,5.7))*sin(2*PI*110*t)+0.05*sin(2*PI*165*t):s=48000:d=8",
            "-i",
            "sung.wav",
            "-filter_complex",
            "amix=inputs=2:normalize=0",
            "-c:a",
            "pcm_f32le",
            "recording.wav",
        ],
    );
    ffmpeg(
        &f,
        &[
            "-f",
            "lavfi",
            "-i",
            r"aevalsrc=0.1*sin(2*PI*26*t)+0.15*between(t\,2.35\,3.2)*sin(2*PI*440*t)+0.15*between(t\,4.65\,5.7)*sin(2*PI*660*t):s=48000:d=8",
            "-c:a",
            "pcm_f32le",
            "room-tone.wav",
        ],
    );
    media(&f, "recording.wav", "recording");
    media(&f, "room-tone.wav", "room-tone");
    f.write("audio.tsx", r#"<timeline>
        <track id="reference" kind="audio">
            <audio id="first" src="recording" start={1} end={3} in={2} out={4} />
            <audio id="second" src="recording" start={5} end={7} in={4} out={6} />
        </track>
        <track id="keep" kind="audio"><audio id="untouched" src="room-tone" start={7} end={8} in={1} out={2} /></track>
    </timeline>"#);
    assert_eq!(
        f.json(&["source", "apply", "$project", "audio.tsx"])["applied"],
        true
    );
    let previous = f.source();
    let guide = audio_guide(&f);
    let [split, clean] = commands(section(&guide, "Split vocals or clean voice"));
    let split = example(&f, &split);
    assert_eq!(split["clips_placed"], 0);
    let vocals = if mutate("unseparated-vocals") {
        read_pcm(&f.path("recording.wav"))[96_000..288_000].to_vec()
    } else {
        read_pcm(&stem(&f, &split, "vocals").1)
    };
    let music = read_pcm(&stem(&f, &split, "no_vocals").1);
    assert_eq!((vocals.len(), music.len()), (192_000, 192_000));
    let dry = read_pcm(&f.path("sung.wav"));
    let dry = &dry[96_000..288_000];
    let gain_against_dry = |stem: &[f32]| {
        stem.iter()
            .zip(dry)
            .map(|(a, b)| f64::from(a * b))
            .sum::<f64>()
            / dry.iter().map(|b| f64::from(*b).powi(2)).sum::<f64>()
    };
    let vocal_gain = gain_against_dry(&vocals);
    let music_gain = gain_against_dry(&music);
    assert!(
        vocal_gain > 0.45 && music_gain.abs() < vocal_gain * 0.58,
        "aligned sung take belongs to vocals: vocal gain {vocal_gain}, instrumental leakage {music_gain}"
    );
    for (a, b) in [(0.53, 1.02), (2.83, 3.40)] {
        let instrumental = amplitude(&music, 110., a, b);
        let voice = amplitude(&vocals, 110., a, b);
        assert!(
            instrumental > 0.065 && voice < instrumental * 0.45,
            "backing pulse belongs to instrumental at excerpt second {a}: {instrumental}, {voice}"
        );
    }
    for (a, b) in [(0.05, 0.24), (1.35, 2.45)] {
        assert!(
            amplitude(&music, 110., a, b) < 0.04,
            "backing pulse starts at the wrong excerpt time"
        );
    }
    let cleaned = example(&f, &clean);
    let voice = if mutate("unseparated-cleanup") {
        read_pcm(&f.path("room-tone.wav"))[96_000..288_000].to_vec()
    } else {
        read_pcm(&stem(&f, &cleaned, "voice").1)
    };
    assert_eq!(voice.len(), 192_000);
    for (freq, active, quiet) in [
        (440., (0.5, 1.0), (0.05, 0.22)),
        (660., (2.8, 3.5), (1.6, 2.4)),
    ] {
        assert!(
            amplitude(&voice, freq, active.0, active.1) > 0.085,
            "missing {freq} Hz marker in the selected excerpt"
        );
        assert!(
            amplitude(&voice, freq, quiet.0, quiet.1) < 0.012,
            "{freq} Hz marker started too early"
        );
    }
    let noisy_excerpt = read_pcm(&f.path("room-tone.wav"));
    let selected_noise = amplitude(&noisy_excerpt, 26., 2.5, 5.5);
    let cleaned_noise = amplitude(&voice, 26., 0.5, 3.5);
    assert!(
        cleaned_noise < selected_noise * 0.3,
        "voice-cleanup must suppress the low-frequency room tone in the selected excerpt: {cleaned_noise} vs {selected_noise}"
    );
    assert_eq!(
        f.source()["project"]["tracks"],
        previous["project"]["tracks"]
    );

    let [place] = commands(section(&guide, "Place full-source stems"));
    let placed = example(&f, &place);
    assert_eq!(
        placed["clips_placed"], 2,
        "full-source workflow places two trimmed uses: {placed}"
    );
    let (vocal_id, _) = stem(&f, &placed, "vocals");
    let (music_id, _) = stem(&f, &placed, "no_vocals");
    if mutate("keep-reference-audible") {
        let source = f.tsx();
        let unmuted = source.replacen("volume={0}", "volume={100}", 1);
        assert_ne!(source, unmuted, "the mutation must restore the mixed audio");
        f.write("unmuted.tsx", &unmuted);
        assert_eq!(
            f.json(&["source", "apply", "$project", "unmuted.tsx"])["applied"],
            true
        );
    }
    let p = Project::load(&f.project).unwrap();
    let audible = plastic_core::plan::audio_clips_with_solo(&p);
    for (id, occurrences) in [
        (vocal_id.as_str(), vec![(1, 3, 2), (5, 7, 4)]),
        (music_id.as_str(), vec![(1, 3, 2), (5, 7, 4)]),
        ("recording", vec![]),
        ("room-tone", vec![(7, 8, 1)]),
    ] {
        let rate = u64::from(p.canvas.sample_rate);
        let ranges = audible
            .iter()
            .filter(|clip| clip.media == id)
            .map(|clip| (clip.dst_start, clip.dst_end, clip.src_start))
            .collect::<Vec<_>>();
        assert_eq!(
            ranges,
            occurrences
                .into_iter()
                .map(|(a, b, c)| (a * rate, b * rate, c * rate))
                .collect::<Vec<_>>(),
            "audible timeline ranges for {id}"
        );
    }
    let reference = p
        .tracks
        .iter()
        .find(|track| track.id == "reference")
        .unwrap();
    assert_eq!(
        reference.items.len(),
        2,
        "silencing does not remove the original items"
    );
    f.json(&[
        "preview",
        "$project",
        "--from",
        "0",
        "--to",
        "8",
        "--out",
        "placed.mp4",
    ]);
    let mix = read_pcm(&f.path("placed.mp4"));
    for (a, b) in [(1.53, 2.02), (5.83, 6.40)] {
        let gain = amplitude(&mix, 110., a, b);
        assert!(
            (0.09..0.17).contains(&gain),
            "one copy of source backing at timeline {a}: {gain}"
        );
    }
    assert!(
        amplitude(&mix, 110., 3.5, 4.5) < 0.01,
        "no stems in the timeline gap"
    );
}

#[test]
fn n10_docs_replacement_narration_captions_only_when_present_or_requested() {
    let f = Fixture::new();
    f.speech();
    say(
        &f,
        "Samantha",
        "reference.aiff",
        "Reference speaker says apples and oranges.",
    );
    media(&f, "speech.wav", "replacement");
    media(&f, "reference.aiff", "reference");
    let body = audio_guide(&f);
    let script = section(&body, "Replace narration and update captions")
        .split_once("```bash replacement-captions.sh\n")
        .unwrap()
        .1
        .split_once("\n```")
        .unwrap()
        .0;
    f.write("replacement-captions.sh", script);
    std::fs::create_dir(f.path("bin")).unwrap();
    symlink(f.command().get_program(), f.path("bin/plastic")).unwrap();
    let mut paths = vec![f.path("bin")];
    paths.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap()));
    let path = std::env::join_paths(paths).unwrap();
    let duration = ffprobe(&f.path("speech.wav"))["format"]["duration"]
        .as_str()
        .unwrap()
        .parse::<f64>()
        .unwrap();
    for (existing_tracks, requested) in [
        (0, "no"),
        (1, "no"),
        (2, "no"),
        (0, "yes"),
        (1, "yes"),
        (2, "yes"),
    ] {
        let captions = (0..existing_tracks)
            .map(|index| {
                format!(
                    r#"<track id="oldcaptions{index}" kind="caption"><caption id="old{index}" start={{6}} end={{7}} captionText="Replace me {index}" /></track>"#
                )
            })
            .collect::<Vec<_>>()
            .join("\n");
        let trim = 0.25;
        f.write("replace.tsx", &format!(r#"<timeline>
            {captions}
            <track id="narration" kind="audio" solo={{true}}><audio id="new" src="replacement" start={{6}} end={{{}}} in={{{trim}}} out={{{duration}}} /></track>
            <track id="reference" kind="audio"><audio id="ref" src="reference" start={{0}} end={{2}} in={{0}} out={{2}} /></track>
        </timeline>"#, 6.0 + duration - trim));
        assert_eq!(
            f.json(&["source", "apply", "$project", "replace.tsx"])["applied"],
            true
        );
        let before = f.source();
        passed(run(
            offline(&f)
                .env("PATH", &path)
                .args(["/bin/bash", "replacement-captions.sh"])
                .arg(&f.project)
                .args(["replacement", requested]),
            None,
        ));
        let after = f.source();
        if existing_tracks == 0 && requested == "no" {
            assert_eq!(after, before, "no captions to replace and none requested");
            assert!(
                !f.project.join("transcript.json").exists(),
                "do not transcribe when captions are not needed"
            );
            continue;
        }
        let tracks = after["project"]["tracks"].as_array().unwrap();
        let caption_tracks = tracks
            .iter()
            .filter(|t| t["kind"] == "caption")
            .collect::<Vec<_>>();
        assert_eq!(
            caption_tracks.len(),
            existing_tracks.max(1),
            "caption generation adds a track only when none exists"
        );
        let caption = caption_tracks[0];
        let words = caption["items"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|item| {
                let start =
                    serde_json::from_value::<plastic_core::time::Time>(item["start"].clone())
                        .unwrap()
                        .secs();
                item["words"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(move |word| (start, word))
            })
            .collect::<Vec<_>>();
        let text = words
            .iter()
            .map(|(_, word)| word["text"].as_str().unwrap().to_ascii_lowercase())
            .collect::<Vec<_>>()
            .join(" ");
        assert!(
            text.contains("brown fox") && !text.contains("apple") && !text.contains("replace me"),
            "replacement words not emitted when requested={requested} with {existing_tracks} existing tracks: {text}"
        );
        if existing_tracks == 2 {
            let before_extra = before["project"]["tracks"]
                .as_array()
                .unwrap()
                .iter()
                .find(|track| track["id"] == "oldcaptions1")
                .unwrap();
            assert_eq!(
                caption_tracks[1],
                before_extra,
                "only the first caption track is replaced; extra tracks stay unchanged"
            );
        }
        assert!(
            words
                .iter()
                .all(|(start, _)| (6.0..6.0 + duration).contains(start)),
            "{words:?}"
        );
        let recognized = example(
            &f,
            &Example::parse(
                "plastic audio transcribe ./demo.plastic replacement --format words --json",
            ),
        );
        assert_eq!(
            recognized["cached"], true,
            "the script must transcribe the replacement media"
        );
        let expected_words = recognized["words"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|word| {
                let start = word["start"].as_f64().unwrap();
                let end = word["end"].as_f64().unwrap();
                end > trim && start < duration
            })
            .map(|word| word["text"].as_str().unwrap().to_ascii_lowercase())
            .collect::<Vec<_>>();
        assert_eq!(
            words
                .iter()
                .map(|(_, word)| word["text"].as_str().unwrap().to_ascii_lowercase())
                .collect::<Vec<_>>(),
            expected_words,
            "all regenerated caption words must be present, with no stale tail"
        );
        let brown = recognized["words"]
            .as_array()
            .unwrap()
            .iter()
            .find(|w| {
                w["text"]
                    .as_str()
                    .is_some_and(|text| text.eq_ignore_ascii_case("brown"))
            })
            .unwrap();
        let (item_start, word) = words
            .iter()
            .find(|(_, w)| w["text"] == brown["text"])
            .unwrap();
        let word_start = serde_json::from_value::<plastic_core::time::Time>(word["start"].clone())
            .unwrap()
            .secs();
        let expected = 6.0 - trim + brown["start"].as_f64().unwrap();
        assert!(
            (item_start + word_start - expected).abs() < 0.005,
            "brown starts at its new timeline time {expected}"
        );
        for track in before["project"]["tracks"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|track| track["kind"] == "audio")
        {
            assert!(
                tracks.contains(track),
                "captioning must not change the audio edit"
            );
        }
    }
}

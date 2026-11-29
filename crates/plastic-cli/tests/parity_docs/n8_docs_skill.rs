use super::{Fixture, commands, doc, frame_pixels, parse_json, passed, section};
use serde_json::{Value, json};

fn mcp(f: &Fixture, name: &str, args: Value) -> String {
    let call = json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{
        "name":name,"arguments":args
    }});
    let reply = parse_json(&passed(f.output(&["mcp"], Some(&format!("{call}\n")))));
    assert_eq!(reply["result"]["isError"], false, "{reply}");
    reply["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn printed_item<'a>(source: &'a str, id: &str) -> &'a str {
    let marker = format!("\n        id=\"{id}\"\n");
    let at = source.find(&marker).unwrap_or_else(|| panic!("missing item {id}"));
    let start = source[..at].rfind("\n      <").unwrap() + 1;
    let block = &source[start..];
    let closing = "\n      />";
    &block[..block.find(closing).unwrap() + closing.len()]
}

#[test]
fn n8_docs_skill_places_checks_fills_and_recovers_an_item_over_mcp() {
    let f = Fixture::new();
    let body = doc(&f, "skill");
    let placeholder = super::super::code_example(&body, "pending-title.tsx").unwrap();
    let read = || mcp(&f, "print_timeline", json!({"project": f.project}));
    let edit = |name, printed: &str, old: &str, new: &str| {
        let rev = printed
            .lines()
            .find_map(|line| line.strip_prefix("// plastic:rev "))
            .unwrap();
        parse_json(&mcp(
            &f,
            name,
            json!({"project": f.project,"rev":rev,
            "edits":[{"oldText":old,"newText":new}]}),
        ))
    };
    let look = || {
        frame_pixels(
            &f,
            &f.json(&[
                "look", "$project", "--at", "1.5", "--width", "320", "--out", "sample",
            ]),
            0,
        )
    };
    let original = read();
    let title = printed_item(&original, "title");
    let insert = format!("{title}\n      {}", placeholder.trim());
    let baseline = look();
    let before = f.source();
    let check = edit("check_timeline", &original, title, &insert);
    assert_eq!(check["ok"], true, "{check}");
    assert_eq!(check["pending"], 1, "{check}");
    assert_eq!(f.source(), before);
    let apply = edit("apply_timeline", &original, title, &insert);
    assert_eq!(apply["applied"], true, "{apply}");
    assert_eq!(look(), baseline, "pending item must not paint");
    let rejected = f.output(&["export", "$project", "pending.mp4"], None);
    assert!(!rejected.status.success() && !f.path("pending.mp4").exists());
    assert!(
        String::from_utf8_lossy(&rejected.stderr)
            .contains("pending placeholder(s) block export: opening")
    );
    let pending = read();
    let item = printed_item(&pending, "opening");
    assert!(item.contains("\n        pending\n"), "{item}");
    let filled = item.replace("\n        pending\n", "\n");
    let text = r#"textContent="A new opening""#;
    let filled = if filled.contains(r#"textContent="""#) {
        filled.replace(r#"textContent="""#, text)
    } else {
        filled.replace("\n      />", &format!("\n        {text}\n      />"))
    };
    assert_ne!(item, filled);
    let checked = edit("check_timeline", &pending, item, &filled);
    assert_eq!(checked["pending"], 0, "{checked}");
    assert!(read().contains(item), "check does not fill the item");
    assert_eq!(
        edit("apply_timeline", &pending, item, &filled)["applied"],
        true
    );
    let draft = read();
    let expected = f.source()["project"].clone();
    let filled_item = printed_item(&draft, "opening");
    assert!(filled_item.contains(text), "{filled_item}");
    let opening = expected["tracks"][0]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == "opening")
        .unwrap();
    for (edge, expected) in [("start", 0.5), ("end", 2.0)] {
        let time = serde_json::from_value::<plastic_core::time::Time>(opening[edge].clone())
            .unwrap();
        assert_eq!(time.secs(), expected);
    }
    assert_eq!(f.json(&["verify", "$project"])["ok"], true);
    let painted = look();
    assert!(
        painted != baseline,
        "filled title must paint at the reserved time"
    );
    assert_eq!(
        edit("apply_timeline", &draft, filled_item, "")["applied"],
        true
    );
    assert!(!read().contains("id=\"opening\""));
    assert_eq!(look(), baseline);
    f.json(&["undo", "$project"]);
    assert_eq!(
        f.source()["project"],
        expected,
        "undo restores the missing item, its ID, and unrelated tracks"
    );
    assert_eq!(look(), painted);
}

#[test]
fn n8_docs_skill_look_uses_live_edits_but_cli_delivery_reads_saved_pixels() {
    use plastic_core::model::Project;
    use std::{
        fs,
        sync::atomic::{AtomicBool, Ordering},
        thread,
        time::Duration,
    };

    let f = Fixture::new();
    for (name, rgb) in [("saved.png", [255, 0, 0]), ("unsaved.png", [0, 255, 0])] {
        let mut png = png::Encoder::new(fs::File::create(f.path(name)).unwrap(), 160, 90);
        png.set_color(png::ColorType::Rgb);
        png.write_header()
            .unwrap()
            .write_image_data(&rgb.repeat(160 * 90))
            .unwrap();
    }
    f.json(&["media", "add", "$project", "saved.png", "--id", "plate"]);
    f.write("plate.tsx", r#"<timeline><track id="picture"><image id="still" src="plate" start={0} end={2}/></track></timeline>"#);
    assert_eq!(
        f.json(&["source", "apply", "$project", "plate.tsx"])["applied"],
        true
    );
    let saved = fs::read(f.project.join("project.json")).unwrap();
    let mut live = Project::load(&f.project).unwrap();
    live.media.get_mut("plate").unwrap().path = f.path("unsaved.png");
    let ipc = f.project.join(".plastic");
    fs::create_dir_all(&ipc).unwrap();
    let state = |last: Value| {
        fs::write(
            ipc.join("next.json"),
            json!({"pid":std::process::id(), "live_look":true,
            "dirty":true, "last_command":last, "project":f.project.canonicalize().unwrap()})
            .to_string(),
        )
        .unwrap();
        fs::rename(ipc.join("next.json"), ipc.join("app.json")).unwrap();
    };
    let look = || f.json(&["look", "$project", "--width", "160", "--out", "app-frame"]);
    let center = |report: &Value| {
        let (w, h, frame) = frame_pixels(&f, report, 0);
        let i = ((w * (h / 2) + w / 2) * 4) as usize;
        <[u8; 3]>::try_from(&frame[i..i + 3]).unwrap()
    };
    let closed = look();
    assert_eq!(closed["rendered_state"], "saved");
    assert_eq!(center(&closed), [255, 0, 0]);
    state(Value::Null);
    let stop = AtomicBool::new(false);
    let outcomes = thread::scope(|s| {
        let mailbox = s.spawn(|| {
            let command = ipc.join("command.json");
            let mut requests = 0;
            while !stop.load(Ordering::Acquire) {
                match fs::read_to_string(&command) {
                    Ok(bytes) => {
                        let request = parse_json(&bytes);
                        assert_eq!(request["cmd"], "snapshot", "{request}");
                        let id = request["id"].as_u64().unwrap();
                        fs::remove_file(&command).unwrap();
                        fs::write(
                            ipc.join(format!("live-look-{id}/snapshot.json")),
                            serde_json::to_vec(&(0.75, &live)).unwrap(),
                        )
                        .unwrap();
                        state(json!(id));
                        requests += 1;
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                        thread::sleep(Duration::from_millis(5))
                    }
                    Err(error) => panic!("read editor mailbox: {error}"),
                }
            }
            requests
        });
        let outputs = (
            f.output(
                &[
                    "--json",
                    "look",
                    "$project",
                    "--width",
                    "160",
                    "--out",
                    "app-frame",
                ],
                None,
            ),
            f.output(
                &[
                    "--json",
                    "preview",
                    "$project",
                    "--from",
                    "0.25",
                    "--to",
                    "1.25",
                    "--out",
                    "saved-preview.mp4",
                ],
                None,
            ),
            f.output(
                &[
                    "--json",
                    "export",
                    "$project",
                    "saved-export.mp4",
                    "--from",
                    "0.25",
                    "--to",
                    "1.25",
                    "--size",
                    "160x90",
                ],
                None,
            ),
        );
        stop.store(true, Ordering::Release);
        (outputs, mailbox.join().unwrap())
    });
    let ((looked, previewed, exported), requests) = outcomes;
    let looked = parse_json(&passed(looked));
    assert_eq!(looked["rendered_state"], "live");
    assert_eq!(looked["frames"][0]["at"], 0.75);
    assert_eq!(center(&looked), [0, 255, 0]);
    passed(previewed);
    passed(exported);
    assert_eq!(requests, 1, "only look asks the editor for unsaved state");
    for name in ["saved-preview.mp4", "saved-export.mp4"] {
        let pixels = super::decode_file(f.path(name), "0.5", "scale=160:90", "1", "rgb24");
        let [r, g, b] = <[u8; 3]>::try_from(&pixels[(45 * 160 + 80) * 3..][..3]).unwrap();
        assert!(
            r > 240 && g < 15 && b < 15,
            "{name} must use saved red, got {r},{g},{b}"
        );
    }
    assert_eq!(fs::read(f.project.join("project.json")).unwrap(), saved);
}

#[cfg(target_os = "macos")]
#[test]
fn n8_docs_hearing_projects_cached_source_words_into_search_and_captions() {
    use super::{run, support};
    use std::{fs, process::Command};

    let f = Fixture::new();
    f.speech();
    let cli = f.command();
    passed(run(
        Command::new("ffmpeg")
            .envs(cli.get_envs().filter_map(|(k, v)| v.map(|v| (k, v))))
            .current_dir(&f.dir.0)
            .args([
                "-nostdin",
                "-v",
                "error",
                "-i",
                "speech.wav",
                "-af",
                "adelay=1000:all=1,apad=pad_dur=1",
                "interview.wav",
            ]),
        None,
    ));
    let duration = support::ffprobe(&f.path("interview.wav"))["format"]["duration"]
        .as_str()
        .unwrap()
        .parse::<f64>()
        .unwrap();
    let end = 6.5 + duration;
    f.json(&[
        "media",
        "add",
        "$project",
        "interview.wav",
        "--id",
        "interview",
    ]);
    f.write("hearing.tsx", &format!(r#"<timeline><track id="interview-track" kind="audio">
        <audio id="interview-cut" src="interview" start={{7}} end={{{end}}} in={{0.5}} out={{{duration}}} />
        </track></timeline>"#));
    assert_eq!(
        f.json(&["source", "apply", "$project", "hearing.tsx"])["applied"],
        true
    );
    let body = doc(&f, "skill");
    let [transcribe, search, caption, silence, levels] = commands(section(&body, "Hearing"));
    let words = transcribe.json(&f);
    let spoken = words["words"].as_array().unwrap();
    let pair = spoken
        .windows(2)
        .find(|pair| {
            pair[0]["text"]
                .as_str()
                .unwrap()
                .eq_ignore_ascii_case("brown")
                && pair[1]["text"]
                    .as_str()
                    .unwrap()
                    .eq_ignore_ascii_case("fox")
        })
        .unwrap_or_else(|| panic!("Whisper must hear 'brown fox': {words}"));
    let number = |value: &Value| value.as_f64().unwrap();
    let (start, finish) = (number(&pair[0]["start"]), number(&pair[1]["end"]));
    assert!(1.0 < start && start < finish && finish < duration - 0.65);
    let transcript = f.project.join("transcript.json");
    let recognized = fs::read(&transcript).unwrap();
    assert_eq!(transcribe.json(&f)["cached"], true);
    let hits = parse_json(&passed(search.output(&f, |arg| {
        if arg == "the plan" { "brown fox" } else { arg }.to_owned()
    })));
    assert_eq!(hits["source"][0]["media"], "interview", "{hits}");
    for (scope, offset) in [("source", 0.0), ("timeline", 6.5)] {
        assert_eq!(hits[scope].as_array().unwrap().len(), 1, "{hits}");
        assert!(
            (number(&hits[scope][0]["start"]) - start - offset).abs() < 0.005,
            "{hits}"
        );
        assert!(
            (number(&hits[scope][0]["end"]) - finish - offset).abs() < 0.005,
            "{hits}"
        );
    }
    assert_eq!(caption.json(&f)["applied"], true);
    assert_eq!(
        fs::read(transcript).unwrap(),
        recognized,
        "captioning reuses the same cached words"
    );
    let saved = f.source();
    let captions = saved["project"]["tracks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|track| track["kind"] == "caption")
        .unwrap();
    let seconds = |value: &Value| {
        serde_json::from_value::<plastic_core::time::Time>(value.clone())
            .unwrap()
            .secs()
    };
    for word in pair {
        let (item, timed) = captions["items"]
            .as_array()
            .unwrap()
            .iter()
            .find_map(|item| {
                item["words"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|timed| timed["text"] == word["text"])
                    .map(|timed| (item, timed))
            })
            .unwrap();
        for edge in ["start", "end"] {
            let absolute = seconds(&item["start"]) + seconds(&timed[edge]);
            assert!(
                (absolute - number(&word[edge]) - 6.5).abs() < 0.005,
                "caption timing for {word}: {item}"
            );
        }
    }
    let silences = silence.json(&f)["silences"].as_array().unwrap().clone();
    assert!(
        silences
            .iter()
            .any(|gap| number(&gap["from"]) < 0.02 && (0.95..1.42).contains(&number(&gap["to"]))),
        "{silences:?}"
    );
    assert!(
        silences.iter().any(
            |gap| number(&gap["from"]) > duration - 1.6 && number(&gap["to"]) > duration - 0.02
        ),
        "{silences:?}"
    );
    let report = levels.json(&f);
    let peak = report["peak"].as_array().unwrap();
    assert_eq!(peak.len(), 100);
    assert!(
        peak[..8].iter().all(|v| number(v) < 0.005) && peak[92..].iter().all(|v| number(v) < 0.005),
        "{report}"
    );
    assert!(
        peak[20..80].iter().any(|v| number(v) > 0.09),
        "speech must have a measurable signal: {report}"
    );
    let loudness = f.json(&["audio", "loudness", "$project", "interview"]);
    assert!(
        (-50.0..-5.0).contains(&number(&loudness["integrated_lufs"]))
            && (-30.0..0.0).contains(&number(&loudness["true_peak_dbtp"])),
        "named source has measurable speech below clipping: {loudness}"
    );
}

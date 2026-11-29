#[path = "../../../parity/contracts/support.rs"]
mod support;

#[path = "parity_docs/workflows.rs"]
mod workflows;

use serde::Deserialize;
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use support::{Fixture, ffprobe, passed};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Topic {
    title: String,
    safe_examples: usize,
    obligations: BTreeMap<String, Vec<String>>,
}

fn topics() -> BTreeMap<String, Topic> {
    support::contract_rows("docs").0
}

#[test]
fn every_docs_fragment_topic_passes() {
    for name in support::contract_rows::<Topic>("docs").1 {
        topic(&name, "every_docs_fragment_topic_passes");
    }
}

fn ledger_ids() -> BTreeSet<String> {
    serde_json::from_str::<Vec<serde_json::Value>>(include_str!(
        "../../../parity/obligations/docs.json"
    ))
    .unwrap()
    .into_iter()
    .map(|row| row["id"].as_str().unwrap().to_owned())
    .collect()
}

// The existing examples_parse_as_cli_commands verifier handles every command.
// This runner only selects the read/inspection commands it can run in scratch.
fn command_examples(body: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut fence = None;
    let mut continuation = String::new();
    for line in body.lines().map(str::trim) {
        if let Some(info) = line.strip_prefix("```") {
            if fence.take().is_none() {
                fence = Some(matches!(
                    info,
                    "" | "sh" | "shell" | "shell-session" | "bash" | "zsh" | "console"
                ));
            }
        } else if fence == Some(true) {
            let line = line.strip_prefix("$ ").unwrap_or(line);
            if let Some(prefix) = line.strip_suffix('\\') {
                continuation.push_str(prefix);
                continuation.push(' ');
            } else {
                continuation.push_str(line);
                out.push(std::mem::take(&mut continuation));
            }
        } else if fence.is_none() {
            out.extend(line.split('`').skip(1).step_by(2).map(str::to_owned));
        }
    }
    let mut seen = BTreeSet::new();
    out.retain(|line| {
        if line.split_whitespace().any(|arg| arg == "--fix-joins") {
            return false;
        }
        if let Some(project) = line.strip_prefix("plastic project show ")
            && !project.split_whitespace().next().is_some_and(|arg| arg.ends_with(".plastic"))
        {
            // The named project needs the rename in the project workflow.
            return false;
        }
        [
            "plastic look ",
            "plastic show ",
            "plastic project show ",
            "plastic source print ",
            "plastic source check ",
            "plastic code check ",
            "plastic verify ",
            "plastic media probe ",
        ]
        .iter()
        .any(|prefix| line.starts_with(prefix))
            && seen.insert(line.clone())
    });
    out
}

fn code_example(body: &str, target: &str) -> Option<String> {
    let blocks = body.split("```").skip(1).step_by(2);
    for block in blocks {
        let Some((info, code)) = block.split_once('\n') else {
            continue;
        };
        if info.split_once(' ').is_some_and(|(language, name)| {
            matches!(language, "tsx" | "jsx") && name == target
        })
            || (target == "scene.tsx"
                && info == "tsx"
                && code.contains("export default function Graphic"))
        {
            return Some(code.to_owned());
        }
    }
    None
}

fn prepare(f: &Fixture, examples: &[String]) {
    let mut timeline = f.source();
    let p = &mut timeline["project"];
    if examples
        .iter()
        .any(|line| line.starts_with("plastic source print ") && line.contains(" --from "))
    {
        // The documented page begins at line 20 and contains 40 lines.
        let titles = p["tracks"][0]["items"].as_array_mut().unwrap();
        let first = titles[0].clone();
        for i in 2..=70 {
            let mut item = first.clone();
            item["id"] = json!(format!("page-title-{i}"));
            item["start"] = json!(format!("{i}s"));
            item["end"] = json!(format!("{}s", i + 1));
            titles.push(item);
        }
    }
    p["media"]["interview"] = p["media"]["source"].clone();
    let put = &mut p["tracks"][1]["items"];
    put[0]["media"] = json!("interview");
    // Keep the examples' original timestamps. All clips reuse the same 3 s asset.
    if examples.iter().any(|s| s.starts_with("plastic look ")) {
        let base = put[0].clone();
        for i in 1..10 {
            let mut item = base.clone();
            item["id"] = json!(format!("repeat-{i}"));
            item["start"] = json!(format!("{}s", i * 3));
            item["end"] = json!(format!("{}s", (i + 1) * 3));
            put.as_array_mut().unwrap().push(item);
        }
    }
    if examples.iter().any(|s| s.contains(" --compare ")) {
        for item in put.as_array_mut().unwrap() {
            item["look"]["color"]["sliders"]["exposure"] = json!(-1.0);
        }
    }
    f.write("docs-project.json", &timeline.to_string());
    f.json(&["source", "apply", "$project", "docs-project.json"]);
    if examples
        .iter()
        .any(|line| line.starts_with("plastic source check ") && line.ends_with(" timeline.tsx"))
        && !examples
            .iter()
            .any(|line| line.ends_with(" > timeline.tsx"))
    {
        f.write("timeline.tsx", &f.tsx());
    }
    f.write(
        "generator.tsx",
        r#"export default <timeline>
      <track name="Titles"><text start={0} end={1} textContent="Generated title" /></track>
    </timeline>;"#,
    );
    for name in ["reference.jpg", "ref.jpg", "badge.png"] {
        fs::copy(f.path("still.png"), f.path(name)).unwrap();
    }
}

fn check_templates(f: &Fixture, body: &str) {
    let scenes: Vec<_> = body.split("```tsx\n").skip(1).collect();
    assert_eq!(scenes.len(), 5, "expected five complete 3D templates");
    let examples = command_examples(body);
    let [example] = examples.as_slice() else { panic!("expected the template review command") };
    let args: Vec<_> = example.split_whitespace().skip(1).collect();
    assert_eq!(args[0..3], ["code", "check", "scene.tsx"]);
    let sheet = args.windows(2).find(|pair| pair[0] == "--sheet").unwrap()[1];
    for (i, scene) in scenes.into_iter().enumerate() {
        let (source, _) = scene.split_once("```").unwrap();
        f.write("scene.tsx", source);
        let report = f.json(&args);
        assert_eq!(report["findings"], json!([]), "template {i}: {report}");
        assert_eq!(report["sheet"], sheet);
        let frames = report["frames"].as_array().unwrap();
        assert_eq!(frames.len(), 6, "template {i}: {report}");
        for row in frames {
            assert_eq!(row["painted"], true, "template {i}: {row}");
        }
        let pixels = |n: usize| {
            let (w, h, pixels) = png_pixels_from_file(f, frames[n]["frame"].as_str().unwrap());
            assert_eq!((w, h), (320, 180));
            pixels
        };
        let first = pixels(0);
        let first_colors = first.as_chunks::<4>().0.iter().collect::<BTreeSet<_>>();
        assert!(first_colors.len() > 8, "template {i} paints a flat frame");
        let last = pixels(5);
        let changed = first.as_chunks::<4>().0.iter().zip(last.as_chunks::<4>().0.iter())
            .filter(|(a, b)| a != b).count();
        assert!(changed > 100, "template {i} kept the same view: {changed}");
        assert_eq!(ffprobe(&f.path(sheet))["streams"][0]["codec_name"], "png");
    }
}

fn execute_bundle_verify(f: &Fixture, argv: &[&str], line: &str) {
    let manifest = Path::new(argv[1]).join("project.json");
    let manifest = manifest.to_str().unwrap();
    let original = json!({
        "format": plastic_core::format_ids::BUNDLE_FORMAT, "version": 1, "media": [],
        "project": {
            "id": "foreign", "tracks": [],
            "timelineItems": [{ "id": "detached", "trackId": "missing" }],
            "media": [
                { "id": "unused-title", "data": { "type": "text" } },
                { "id": "unused-code", "data": { "type": "code" } }
            ]
        }
    }).to_string();
    f.write(manifest, &original);

    let output = f.output(argv, None);
    assert_eq!(output.status.code(), Some(1), "{line}: {output:?}");
    let report = support::parse_json(&String::from_utf8(output.stdout).unwrap());
    assert_eq!(report["ok"], false, "{line}: {report}");
    assert_eq!(report["id"], "foreign", "{line}: {report}");
    assert_eq!(report["errors"], 1, "{line}: {report}");
    assert_eq!(report["warnings"], 2, "{line}: {report}");
    let issues = report["issues"].as_array().unwrap();
    assert_eq!(issues.len(), 3, "{line}: {report}");
    assert_eq!(issues[0]["ruleId"], "missing-track", "{line}: {report}");
    assert_eq!(issues[0]["severity"], "error", "{line}: {report}");
    assert_eq!(issues[0]["itemIds"], json!(["detached"]), "{line}: {report}");
    for (issue, media) in issues[1..].iter().zip(["unused-title", "unused-code"]) {
        assert_eq!(issue["ruleId"], "orphaned-graphics", "{line}: {issue}");
        assert_eq!(issue["severity"], "warning", "{line}: {issue}");
        assert!(issue["description"].as_str().unwrap().contains(media), "{line}: {issue}");
    }
    assert_eq!(fs::read(f.path(manifest)).unwrap(), original.as_bytes());
    assert_eq!(fs::read_dir(f.path(argv[1])).unwrap().count(), 1);
}

fn execute(f: &Fixture, body: &str, line: &str) {
    let (command, redirect) = line
        .split_once(" > ")
        .map_or((line, None), |(cmd, out)| (cmd, Some(out)));
    // No shell expansion, operators, pipelines, or paths outside scratch.
    let mut argv: Vec<_> = command.split_whitespace().skip(1).collect();
    assert!(
        argv.iter().all(
            |arg| !arg.contains([';', '|', '&', '<', '>', '`', '$', '"', '\''])
                && !arg.starts_with('/')
                && !arg.contains("..")
        ),
        "unsafe example: {line}"
    );
    if matches!(argv.as_slice(), ["verify", bundle, ..] if bundle.ends_with(".bundle")) {
        execute_bundle_verify(f, &argv, line);
        return;
    }
    for arg in &mut argv {
        if arg.ends_with(".plastic") {
            *arg = "$project";
        }
    }
    let read_before = || fs::read(f.project.join("project.json")).unwrap();
    let before = read_before();
    if argv.starts_with(&["source", "print"]) && argv.contains(&"--tsx") {
        let tsx = passed(f.output(&argv, None));
        assert!(
            tsx.contains("plastic:rev") && tsx.contains("Parity title"),
            "{line}"
        );
        if let Some(path) = redirect {
            assert!(
                Path::new(path).file_name().is_some_and(|name| name == path),
                "{line}"
            );
            f.write(path, &tsx);
        }
    } else if argv.starts_with(&["code", "check"]) {
        let source = code_example(body, argv[2])
            .unwrap_or_else(|| panic!("no documented program for {line}"));
        f.write(argv[2], &source);
        // The authored check still runs at its documented duration and flags.
        // Use a smaller drawing canvas when the example does not specify one.
        if !argv.contains(&"--width") && !argv.contains(&"--height") {
            argv.extend(["--width", "640", "--height", "360"]);
        }
        if !argv.contains(&"--out") {
            argv.extend(["--out", "graphic-frames"]);
        }
        let args: Vec<_> = argv.iter().copied().filter(|a| *a != "--json").collect();
        let result = f.json(&args);
        assert_eq!(result["findings"], json!([]), "{line}: {result}");
        let frames = result["frames"].as_array().unwrap();
        assert_eq!(frames.len(), 6, "{line}: {result}");
        assert!(
            frames[1..].iter().all(|f| f["painted"] == true),
            "{line}: {result}"
        );
        if let Some(sheet) = argv.iter().position(|arg| *arg == "--sheet") {
            assert_eq!(
                ffprobe(&f.path(argv[sheet + 1]))["streams"][0]["codec_type"],
                "video"
            );
        }
        if argv[2] == "orbit.tsx" {
            let pixels = |i: usize| {
                let path = f.path(frames[i]["frame"].as_str().unwrap());
                support::png_pixels(&fs::read(path).unwrap()).2
            };
            // Time only changes the camera position in the published example.
            assert_ne!(pixels(1), pixels(5), "{line}: camera view did not change");
        }
        if argv[2] == "tag.tsx" && argv.contains(&"--sheet") {
            f.write(
                "blank.tsx",
                "export default function Graphic(_input) { return null; }",
            );
            let blank = f.output(
                &[
                    "--json",
                    "code",
                    "check",
                    "blank.tsx",
                    "--width",
                    "640",
                    "--height",
                    "360",
                    "--duration",
                    "0.03",
                ],
                None,
            );
            assert_eq!(blank.status.code(), Some(1), "{line}: {blank:?}");
            let report = support::parse_json(&String::from_utf8(blank.stdout).unwrap());
            assert_eq!(report["painted"], 0, "{line}: {report}");
        }
    } else {
        let args: Vec<_> = argv.iter().copied().filter(|a| *a != "--json").collect();
        let result = f.json(&args);
        let option = |flag| {
            argv.iter()
                .position(|arg| *arg == flag)
                .map(|i| argv[i + 1])
        };
        match argv.as_slice() {
            ["look", ..] => {
                let frames = result["frames"].as_array().unwrap();
                assert!(!frames.is_empty(), "{line}");
                let actual: Vec<_> = frames.iter().map(|f| f["at"].as_f64().unwrap()).collect();
                if let Some(at) = option("--at") {
                    let requested: Vec<_> = at
                        .split(',')
                        .map(|time| time.parse::<f64>().unwrap())
                        .collect();
                    assert_eq!(actual, requested, "{line}");
                }
                if option("--at").is_none() && option("--range").is_none() {
                    assert_eq!(actual, [0.0], "{line}");
                    assert_eq!(frames[0]["frame"], "closed-review/frame-0.000.png");
                    let first = f.json(&["look", "$project", "--at", "0", "--out", "explicit"]);
                    let first_path = first["frames"][0]["frame"].as_str().unwrap();
                    assert_eq!(
                        png_pixels_from_file(f, first_path),
                        png_pixels_from_file(f, "closed-review/frame-0.000.png"),
                        "{line}: default frame differs from the saved first frame"
                    );
                }
                if let (Some(range), Some(every)) = (option("--range"), option("--every")) {
                    let (start, end) = range.split_once(',').unwrap();
                    let (start, end, step): (f64, f64, f64) = (
                        start.parse().unwrap(),
                        end.parse().unwrap(),
                        every.parse().unwrap(),
                    );
                    let requested: Vec<_> = (0..=((end - start) / step) as usize)
                        .map(|i| start + i as f64 * step)
                        .collect();
                    assert_eq!(actual, requested, "{line}");
                }
                let codec = if option("--format") == Some("jpeg") {
                    "mjpeg"
                } else {
                    "png"
                };
                for row in frames {
                    let file = f.path(row["frame"].as_str().unwrap());
                    assert!(file.canonicalize().unwrap().starts_with(&f.dir.0), "{line}");
                    assert_eq!(ffprobe(&file)["streams"][0]["codec_name"], codec, "{line}");
                    if argv.contains(&"--stats") || option("--reference").is_some() {
                        assert!(
                            row["stats"]["exposure"]["mean"].is_number(),
                            "{line}: {row}"
                        );
                    }
                    if argv.contains(&"--compare") {
                        let ungraded = f.path(row["before"].as_str().unwrap());
                        assert!(
                            ungraded.canonicalize().unwrap().starts_with(&f.dir.0),
                            "{line}"
                        );
                        assert_eq!(ungraded.parent().unwrap().file_name().unwrap(), "before");
                        assert_ne!(
                            fs::read(&file).unwrap(),
                            fs::read(ungraded).unwrap(),
                            "{line}"
                        );
                        if argv.contains(&"--stats") || option("--reference").is_some() {
                            let mean = |stats: &serde_json::Value| {
                                stats["exposure"]["mean"].as_f64().unwrap()
                            };
                            assert!(
                                mean(&row["stats"]) < mean(&row["before_stats"]),
                                "{line}: {row}"
                            );
                        }
                    }
                    if option("--reference").is_some() {
                        let distance = row["distance_to_reference"].as_f64().unwrap();
                        assert!(distance > 0.0, "{line}: {row}");
                        if argv.contains(&"--compare") {
                            assert_ne!(
                                Some(distance),
                                row["before_distance_to_reference"].as_f64(),
                                "{line}: {row}"
                            );
                            assert!(
                                row["before_distance_to_reference"].is_number(),
                                "{line}: {row}"
                            );
                        }
                    }
                }
                if let Some(sheet) = option("--sheet") {
                    assert_eq!(result["sheet"], sheet, "{line}");
                    assert_eq!(
                        ffprobe(&f.path(sheet))["streams"][0]["codec_type"],
                        "video",
                        "{line}"
                    );
                }
            }
            ["show", ..] | ["project", "show", ..] => assert_eq!(result["name"], "clip", "{line}"),
            ["source", "print", ..]
                if option("--from").is_some() && option("--lines").is_some() =>
            {
                let from: usize = option("--from").unwrap().parse().unwrap();
                let count: usize = option("--lines").unwrap().parse().unwrap();
                let source = f.tsx();
                let lines = source.split_inclusive('\n').collect::<Vec<_>>();
                let end = from + count - 1;
                assert!(
                    lines.len() > end,
                    "fixture needs lines beyond the documented page"
                );
                assert_eq!(result["from"], from, "{line}: {result}");
                assert_eq!(result["to"], end, "{line}: {result}");
                assert_eq!(result["lines"], lines.len(), "{line}: {result}");
                assert_eq!(result["source"], lines[from - 1..end].concat(), "{line}");
            }
            ["source", "print", ..] => assert_eq!(result["project"]["name"], "clip", "{line}"),
            ["source", "check", ..] => {
                assert_eq!(result["ok"], true, "{line}: {result}");
                let ops = result["ops"].as_array().unwrap();
                if argv.contains(&"--eval") {
                    assert!(
                        ops.iter()
                            .any(|op| op.as_str().is_some_and(|op| op.starts_with("addItem"))),
                        "{line}: {result}"
                    );
                } else {
                    assert!(ops.is_empty(), "{line}: {result}");
                }
            }
            ["verify", ..] => {
                assert_eq!(result["ok"], true, "{line}: {result}")
            }
            ["media", "probe", ..] => {
                assert_eq!(result["video"]["width"], 160, "{line}");
                assert_eq!(result["duration"].as_f64(), Some(3.0), "{line}");
            }
            _ => panic!("unexpected example: {line}"),
        }
    }
    assert_eq!(read_before(), before, "example changed the source: {line}");
}

fn png_pixels_from_file(f: &Fixture, name: &str) -> (u32, u32, Vec<u8>) {
    support::png_pixels(&fs::read(f.path(name)).unwrap())
}

fn assert_guide_quotes(name: &str, topic: &Topic, body: &str) {
    assert!(
        body.contains(&topic.title),
        "{name}: unexpected topic: {body}"
    );
    for (id, markers) in &topic.obligations {
        assert!(!markers.is_empty(), "{id}: missing documentation evidence");
        for marker in markers {
            assert!(body.contains(marker), "{id}: missing {marker:?} in {name}");
        }
    }
}

fn topic(name: &str, test: &str) {
    let topics = topics();
    let topic = &topics[name];
    let f = Fixture::new();
    let body = passed(f.output(&["docs", name], None));
    assert_guide_quotes(name, topic, &body);
    let safe = if matches!(name, "code" | "shader" | "motion-graphics") {
        // These examples make and inspect an edit as one workflow.
        Vec::new()
    } else if name == "source" {
        // The named workflows run the later shell blocks in order.
        command_examples(body.split_once("## Edit exact text over MCP").unwrap().0)
    } else if name == "color-grading" {
        command_examples(body.split_once("## Put a grade on a timed adjustment").unwrap().0)
    } else {
        command_examples(&body)
    };
    assert_eq!(safe.len(), topic.safe_examples, "{name}: {safe:?}");
    // The parity runner selects topic tests by exact verifier ID.
    let ledger: serde_json::Value =
        serde_json::from_str(include_str!("../../../parity/obligations/docs.json")).unwrap();
    let verifier = format!("cargo:plastic-cli::parity_docs_contract::{test}");
    for row in ledger.as_array().unwrap() {
        if row["status"] == "verified"
            && row["verifiers"]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v["id"] == verifier)
        {
            let obligation = row["id"].as_str().unwrap();
            assert!(
                topic.obligations.contains_key(obligation),
                "{obligation}: no content check"
            );
            assert!(
                !safe.is_empty(),
                "{obligation}: topic has no executable example"
            );
        }
    }
    if name == "3d-scene-templates" {
        check_templates(&f, &body);
    } else if !safe.is_empty() {
        prepare(&f, &safe);
        for line in safe {
            execute(&f, &body, &line);
        }
    }
}

#[test]
fn doc_verify_exit_on_error() {
    let f = Fixture::new();
    let body = passed(f.output(&["docs", "verify"], None));
    assert!(body.contains("A report with `ok: false` exits with status 1."));
    assert_eq!(f.json(&["verify", "$project"])["ok"], true);
    fs::rename(f.path("clip.mp4"), f.path("offline.mp4")).unwrap();
    let before = fs::read(f.project.join("project.json")).unwrap();
    let out = f.output(&["verify", "$project", "--json"], None);
    assert_eq!(out.status.code(), Some(1));
    let report = support::parse_json(&String::from_utf8(out.stdout).unwrap());
    assert_eq!(report["ok"], false);
    assert!(
        report["problems"][0]
            .as_str()
            .unwrap()
            .contains("media source file is missing")
    );
    assert_eq!(fs::read(f.project.join("project.json")).unwrap(), before);
}

#[test]
fn premiere_guide_documents_the_mcp_import_signature() {
    let f = Fixture::new();
    let body = passed(f.output(&["docs", "premiere"], None));
    assert!(
        body.contains("MCP: `import_premiere` takes `file` and optional `sequence` and `out`."),
        "MCP tool signature missing from premiere guide: {body}"
    );
}

macro_rules! topics {
    ($($test:ident => $name:literal),+ $(,)?) => {
        $(#[test] fn $test() { topic($name, stringify!($test)); })+
        #[test]
        fn every_topic_has_an_exact_test() {
            let mut names = vec![$($name),+];
            names.sort_unstable();
            let fragments = support::contract_rows::<Topic>("docs").1;
            assert_eq!(topics().keys().filter(|name| !fragments.contains(*name)).map(String::as_str).collect::<Vec<_>>(), names);
            let ids = ledger_ids();
            for (topic, contract) in topics() {
                for obligation in contract.obligations.keys() {
                    assert!(ids.contains(obligation), "{topic}: stale mapping {obligation}");
                }
            }
        }
    }
}

topics! {
    doc_3d_scene_templates => "3d-scene-templates",
    doc_3d_scenes => "3d-scenes",
    doc_app => "app",
    doc_audio => "audio",
    doc_audio_reuse => "audio-reuse",
    doc_behind_subject_compositing => "behind-subject-compositing",
    doc_capture => "capture",
    doc_code => "code",
    doc_color_grading => "color-grading",
    doc_download => "download",
    doc_export => "export",
    doc_history => "history",
    doc_look => "look",
    doc_media => "media",
    doc_motion_graphics => "motion-graphics",
    doc_preview => "preview",
    doc_project => "project",
    doc_proxy => "proxy",
    doc_shader => "shader",
    doc_skill => "skill",
    doc_source => "source",
    doc_synced_captions => "synced-captions",
    doc_verify => "verify",
}

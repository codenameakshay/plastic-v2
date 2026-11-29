#[path = "../../../parity/contracts/support.rs"]
mod support;

#[path = "parity_media/expected.rs"]
mod expected;

use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;
use std::sync::OnceLock;
use support::{Fixture, HttpFixture, Scratch, assert_fields, ffprobe, parse_json, passed, png_pixels};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Contract {
    fixture: FixtureKind,
    steps: Vec<Step>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum FixtureKind {
    Tiny,
    Signal,
    Speech,
    Graded,
    Transcript,
    SourceEdited,
    SourceConflict,
    Generator,
    GraphicAsset,
    MissingMedia,
    Relink,
    Web,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Step {
    args: Vec<String>,
    #[serde(default)]
    plain: bool,
    #[serde(default)]
    unchanged: bool,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    exit: Option<i32>,
    #[serde(default)]
    output: Option<String>,
    #[serde(default)]
    lines: Option<usize>,
    #[serde(default)]
    fields: BTreeMap<String, Value>,
    #[serde(default)]
    files: Vec<FileCheck>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum FileCheck {
    Probe {
        path: String,
        fields: Value,
    },
    Reported {
        pointer: String,
        fields: Value,
    },
    Different {
        a: String,
        b: String,
    },
    Same {
        a: String,
        b: String,
    },
    Text {
        path: String,
        contains: String,
    },
    Pixel {
        path: String,
        x: usize,
        y: usize,
        rgb: [u8; 3],
    },
    Missing {
        path: String,
    },
    Tiles {
        path: String,
        #[serde(flatten)]
        tiles: expected::Tiles,
    },
    AudioLevels {
        path: String,
        fields: Value,
    },
}

fn rows() -> &'static (BTreeMap<String, Contract>, std::collections::BTreeSet<String>) {
    static CONTRACTS: OnceLock<(BTreeMap<String, Contract>, std::collections::BTreeSet<String>)> = OnceLock::new();
    CONTRACTS.get_or_init(|| support::contract_rows("cli"))
}

fn contracts() -> &'static BTreeMap<String, Contract> {
    &rows().0
}

#[test]
fn every_cli_fragment_row_passes() {
    for id in &rows().1 {
        contract(id);
    }
}

fn contract(id: &str) {
    let c = &contracts()[id];
    assert!(!c.steps.is_empty(), "{id}");
    let f = Fixture::new();
    let http = match c.fixture {
        FixtureKind::Tiny => None,
        FixtureKind::Signal => {
            expected::write_signal(&f);
            None
        }
        FixtureKind::Speech => {
            f.speech();
            None
        }
        FixtureKind::Graded => {
            f.json(&[
                "set",
                "$project",
                "clip",
                r#"{"look":{"color":{"sliders":{"exposure":-1}}}}"#,
            ]);
            None
        }
        FixtureKind::Transcript => {
            f.transcript();
            None
        }
        FixtureKind::SourceEdited => {
            f.write("edited.tsx", &support::edit_printed_title(&f.tsx()));
            None
        }
        FixtureKind::SourceConflict => {
            let candidate = support::edit_printed_title(&f.tsx());
            assert_ne!(candidate, f.tsx());
            f.write("candidate.tsx", &candidate);
            f.set_title("Editor title");
            None
        }
        FixtureKind::Generator => {
            f.write(
                "generator.tsx",
                r#"const words = ["Generated one", "Generated two"];
export default <timeline><track name="Captions">{words.map((text, i) =>
  <text id={`generated-${i}`} start={i} end={i + 1} textContent={text} />
)}</track></timeline>;"#,
            );
            None
        }
        FixtureKind::GraphicAsset => {
            f.write("graphic.tsx", r#"export default function Graphic({ assets }) {
              return <img src={assets.badge.url} style={{ position: "absolute", left: 0, top: 0, width: 16, height: 12 }} />;
            }"#);
            None
        }
        FixtureKind::MissingMedia => {
            assert_eq!(f.json(&["verify", "$project"])["ok"], true);
            fs::rename(f.path("clip.mp4"), f.path("missing.mp4")).unwrap();
            None
        }
        FixtureKind::Relink => {
            fs::rename(f.path("clip.mp4"), f.path("replacement.mp4")).unwrap();
            None
        }
        FixtureKind::Web => Some(HttpFixture::new()),
    };
    let expand = |s: &str| {
        let s = f.expand(s);
        http.as_ref()
            .map_or_else(|| s.clone(), |http| http.expand(&s))
    };
    for step in &c.steps {
        let args: Vec<_> = step.args.iter().map(|s| expand(s)).collect();
        assert!(
            !args.iter().any(|a| a == "--help" || a == "-h"),
            "{id}: help is not a contract"
        );
        if args.iter().any(|a| a == "--audio-only") {
            assert!(
                std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
                    .any(|dir| dir.join("yt-dlp").is_file()),
                "install yt-dlp before running the loopback download contract"
            );
        }
        let mut argv: Vec<_> = args.iter().map(String::as_str).collect();
        if !step.plain {
            argv.insert(0, "--json");
        }
        let before = step
            .unchanged
            .then(|| fs::read(f.project.join("project.json")).unwrap());
        let out = f.output(&argv, None);
        if let Some(error) = &step.error {
            let stderr = String::from_utf8(out.stderr).unwrap();
            assert!(
                !out.status.success() && stderr.contains(error),
                "{argv:?}: {}: {stderr}",
                out.status
            );
        } else {
            let stdout = if let Some(code) = step.exit {
                assert_eq!(out.status.code(), Some(code), "{argv:?}: {out:?}");
                String::from_utf8(out.stdout).unwrap()
            } else {
                passed(out)
            };
            if let Some(want) = &step.output {
                assert!(stdout.contains(want), "{argv:?}: {stdout}");
            }
            if let Some(lines) = step.lines {
                assert_eq!(stdout.lines().count(), lines, "{argv:?}: {stdout}");
            }
            let report = if step.plain {
                Value::Null
            } else {
                parse_json(&stdout)
            };
            assert_fields(
                &report,
                &support::expand_value(&json!(step.fields), &expand),
            );
            for check in &step.files {
                let path = |s: &str| f.path(&expand(s));
                let read = |s: &str| fs::read(path(s)).unwrap();
                match check {
                    FileCheck::Probe { path: p, fields } => {
                        assert_fields(&ffprobe(&path(p)), fields)
                    }
                    FileCheck::Reported { pointer, fields } => {
                        let p = Path::new(report.pointer(pointer).and_then(Value::as_str).unwrap());
                        assert!(
                            p.canonicalize().unwrap().starts_with(&f.dir.0),
                            "artifact outside fixture: {p:?}"
                        );
                        assert_fields(&ffprobe(&path(p.to_str().unwrap())), fields);
                    }
                    FileCheck::Different { a, b } => assert_ne!(read(a), read(b), "{a} vs {b}"),
                    FileCheck::Same { a, b } => assert_eq!(read(a), read(b), "{a} vs {b}"),
                    FileCheck::Text { path, contains } => assert!(
                        String::from_utf8(read(path)).unwrap().contains(contains),
                        "{path} missing {contains:?}"
                    ),
                    FileCheck::Pixel { path, x, y, rgb } => {
                        let (w, h, px) = png_pixels(&read(path));
                        assert!(*x < w as usize && *y < h as usize);
                        let stride = px.len() / (w * h) as usize;
                        let offset = (y * w as usize + x) * stride;
                        assert_eq!(&px[offset..offset + 3], rgb, "{path} at {x},{y}");
                    }
                    FileCheck::Missing { path: p } => assert!(!path(p).exists(), "{p}"),
                    FileCheck::Tiles { path, tiles } => {
                        expected::assert_tiles(&f, &read(path), tiles)
                    }
                    FileCheck::AudioLevels { path: name, fields } => assert_fields(
                        &f.json(&["audio", "levels", "$project", path(name).to_str().unwrap(), "--points", "5"]),
                        fields,
                    ),
                }
            }
        }
        if let Some(before) = before {
            assert_eq!(
                fs::read(f.project.join("project.json")).unwrap(),
                before,
                "{argv:?} changed the timeline"
            );
        }
    }
}

#[test]
fn parity_node_verifier_uses_the_resolved_browser() {
    let root = Scratch::new();
    let write = |name: &str, body: &str| {
        let path = root.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, body).unwrap();
        path
    };
    let chrome = write(
        "home/Library/Caches/ms-playwright/chromium_headless_shell-1255/chrome-headless-shell-mac-arm64/chrome-headless-shell",
        "#!/bin/sh\nprintf 'fixture browser'\n",
    );
    fs::set_permissions(chrome, fs::Permissions::from_mode(0o700)).unwrap();
    write(
        "parity/schema.json",
        include_str!("../../../parity/schema.json"),
    );
    write(
        "parity/tools/node-verifier.mjs",
        include_str!("../../../parity/tools/node-verifier.mjs"),
    );
    write(
        "tools/code-render/determinism.test.mjs",
        r#"
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import test from 'node:test';
test('launch resolved browser', () => {
  assert.equal(execFileSync(process.env.PLASTIC_CHROME, { encoding: 'utf8' }), 'fixture browser');
});
"#,
    );
    let id = "node:tools/code-render/determinism.test.mjs::launch resolved browser";
    write("parity/obligations/fixture.json", &json!([{
        "id": "parity.fixture", "area": "parity", "title": "Launch the resolved browser",
        "reference_evidence": [{"kind": "code", "ref": "fixture", "quote": "browser proof"}],
        "plastic_owner": "fixture", "verifiers": [{"kind": "workflow", "id": id}],
        "status": "verified", "notes": "Fixture for the parity runner"
    }]).to_string());
    let out = Command::new(env!("CARGO_BIN_EXE_plastic"))
        .current_dir(&root.0)
        .env("HOME", root.0.join("home"))
        .env_remove("PLASTIC_CHROME")
        .args(["parity", "--area", "parity", "--json"])
        .output()
        .unwrap();
    let report = parse_json(&passed(out));
    assert_eq!(report["verifiers"][id]["outcome"], "passed");
    assert_eq!(report["counts"]["verified"], 1);
}

#[test]
fn cli_audio_captions_respects_the_requested_language() {
    let f = Fixture::new();
    f.speech();
    let mut source = f.source();
    source["project"]["tracks"][1]["muted"] = json!(true);
    f.write("speech-only.json", &source.to_string());
    f.json(&["source", "apply", "$project", "speech-only.json"]);
    let before = f.source();
    let result = f.json(&["audio", "captions", "$project", "--language", "en", "--words", "2"]);
    assert_eq!(result["applied"], false);
    assert!(result["source"].as_str().unwrap().contains("captionText=\"brown fox\""), "{result}");

    let error = f.output(&["audio", "captions", "$project", "--language", "zzz"], None);
    assert_eq!(error.status.code(), Some(1), "{error:?}");
    let stderr = String::from_utf8(error.stderr).unwrap();
    assert!(stderr.contains("unknown language 'zzz'"), "{stderr}");
    assert_eq!(f.source(), before);
    assert!(!f.project.join("transcript.json").exists());
}

#[test]
fn cli_root_lists_and_dispatches_subcommands() {
    let f = Fixture::new();
    let help = passed(f.output(&["--help"], None));
    assert!(help.contains("Usage: plastic [OPTIONS] <COMMAND>"), "{help}");
    for subcommand in ["project", "media", "source", "mcp"] {
        assert!(help.lines().any(|row| row.split_whitespace().next() == Some(subcommand)),
            "{subcommand} is missing from root help");
    }
    let unknown = f.output(&["not-a-plastic-command"], None);
    assert_eq!(unknown.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&unknown.stderr).contains("unrecognized subcommand"));
    assert_eq!(f.json(&["show", "$project"])["name"], "clip");
}

#[test]
fn cli_version_flags_report_the_installed_release() {
    let f = Fixture::new();
    let expected = format!("plastic {}\n", env!("CARGO_PKG_VERSION"));
    for flag in ["--version", "-V"] {
        let out = f.output(&[flag], None);
        assert!(out.stderr.is_empty(), "{out:?}");
        assert_eq!(passed(out), expected);
    }
}

#[test]
fn cli_doctor_counts_valid_projects_without_opening_them() {
    let f = Fixture::new();
    let doctor = || {
        let out = f.output(&["--json", "doctor"], None);
        let report = parse_json(&String::from_utf8(out.stdout).unwrap());
        assert_eq!(out.status.code(), Some(1), "the fixture home has no Whisper model");
        assert_eq!(report["whisper_model"]["present"], false);
        report
    };
    let report = doctor();
    assert_eq!(report["library"], json!(f.path("library")));
    assert_eq!(report["project_count"], 1);
    assert!(report["tools"]["ffmpeg"].as_str().unwrap().ends_with("/ffmpeg"));
    let mut saved = parse_json(&fs::read_to_string(f.project.join("project.json")).unwrap());
    saved["project"]["id"] = json!("second-edit");
    saved["project"]["name"] = json!("Second edit");
    f.write("library/legacy.plastic/project.json", &saved.to_string());
    f.write("library/legacy.plastic/.project-transaction.json", "not JSON");
    f.write("library/damaged.plastic/project.json", "not JSON");
    assert_eq!(doctor()["project_count"], 2);
    let legacy = f.path("library/legacy.plastic");
    assert!(!legacy.join(".project.lock").exists());
    assert_eq!(fs::read(legacy.join(".project-transaction.json")).unwrap(), b"not JSON");
}

#[test]
fn cli_look_sheet_contains_ordered_frames_and_time_labels() {
    let f = Fixture::new();
    let report = f.json(&["look", "$project", "--at", "0.5,2", "--out", "looks", "--sheet", "sheet.png"]);
    assert_eq!(report["sheet"], "sheet.png");
    let image = |name| png_pixels(&fs::read(f.path(name)).unwrap());
    let (width, height, sheet) = image("sheet.png");
    assert_eq!(width, 960);
    let stride = sheet.len() / (width * height) as usize;
    let pixel = |x, y| &sheet[(y * width + x) as usize * stride..][..3];
    // The fixture has a hard color cut. Compare interior pixels away from
    // text and edges, allowing for FFmpeg's YUV conversion during tiling.
    let frames = ["looks/frame-0.500.png", "looks/frame-2.000.png"].map(image);
    let distance = |tile: u32, (w, h, frame): &(u32, u32, Vec<u8>)| {
        let stride = frame.len() / (w * h) as usize;
        let mut total = 0;
        for y in [20, 40, 60] {
            for x in [20, 40, 60, 80, 100, 120, 140] {
                let start = (y * w + x) as usize * stride;
                let got = pixel(480 * tile + 3 * x, 3 * y);
                total += got.iter().zip(&frame[start..start + 3])
                    .map(|(a, b)| u32::from(a.abs_diff(*b))).sum::<u32>();
            }
        }
        total / 63
    };
    for i in 0..2 {
        let same = distance(i as u32, &frames[i]);
        let swapped = distance(i as u32, &frames[1 - i]);
        assert!(same < 35 && swapped > same + 25, "tile {i}: expected distance {same}, swapped {swapped}");
    }
    let filters = std::process::Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-filters"]).output().unwrap();
    assert!(filters.status.success(), "{filters:?}");
    if String::from_utf8_lossy(&filters.stdout).lines()
        .any(|line| line.split_whitespace().nth(1) == Some("drawtext"))
    {
        assert_eq!(height, 302);
        let band = |x| (270..height).flat_map(|y| (x..x + 480).map(move |x| (x, y)))
            .map(|(x, y)| pixel(x, y)[0] > 160).collect::<Vec<_>>();
        let (first, second) = (band(0), band(480));
        assert!(first.iter().filter(|&&white| white).count() > 20);
        assert!(second.iter().filter(|&&white| white).count() > 20);
        assert_ne!(first, second, "the two tiles must have distinct time labels");
    } else {
        assert_eq!(height, 270);
    }
}

macro_rules! contracts {
    ($($name:ident => $id:literal),+ $(,)?) => {
        $(#[test] fn $name() { contract($id); })+
        #[test]
        fn every_cli_row_has_an_exact_test() {
            assert_eq!(
                contracts().keys().filter(|id| !rows().1.contains(*id)).map(String::as_str).collect::<Vec<_>>(),
                { let mut ids = vec![$($id),+]; ids.sort_unstable(); ids },
            );
        }
    }
}

contracts! {
    contract_cli_audio => "cli.audio",
    contract_cli_audio_captions => "cli.audio.captions",
    contract_cli_audio_captions_apply => "cli.audio.captions.apply",
    contract_cli_audio_captions_name => "cli.audio.captions.name",
    contract_cli_audio_captions_preset => "cli.audio.captions.preset",
    contract_cli_audio_captions_words => "cli.audio.captions.words",
    contract_cli_audio_levels => "cli.audio.levels",
    contract_cli_audio_levels_points => "cli.audio.levels.points",
    contract_cli_audio_loudness => "cli.audio.loudness",
    contract_cli_audio_process => "cli.audio.process",
    contract_cli_audio_process_from => "cli.audio.process.from",
    contract_cli_audio_process_to => "cli.audio.process.to",
    contract_cli_audio_search => "cli.audio.search",
    contract_cli_audio_transcribe => "cli.audio.transcribe",
    contract_cli_audio_transcribe_force => "cli.audio.transcribe.force",
    contract_cli_audio_transcribe_format => "cli.audio.transcribe.format",
    contract_cli_audio_transcribe_language => "cli.audio.transcribe.language",
    contract_cli_audio_transcribe_timeline => "cli.audio.transcribe.timeline",
    contract_cli_audio_silence_min => "cli.audio.silence.min",
    contract_cli_audio_silence_threshold => "cli.audio.silence.threshold",
    contract_cli_capture => "cli.capture",
    contract_cli_capture_full_page => "cli.capture.full-page",
    contract_cli_capture_height => "cli.capture.height",
    contract_cli_capture_out => "cli.capture.out",
    contract_cli_capture_project => "cli.capture.project",
    contract_cli_capture_scale => "cli.capture.scale",
    contract_cli_capture_selector => "cli.capture.selector",
    contract_cli_capture_theme => "cli.capture.theme",
    contract_cli_capture_wait => "cli.capture.wait",
    contract_cli_capture_width => "cli.capture.width",
    contract_cli_code => "cli.code",
    contract_cli_code_check_duration => "cli.code.check.duration",
    contract_cli_code_check_frames => "cli.code.check.frames",
    contract_cli_code_check_height => "cli.code.check.height",
    contract_cli_code_check_out => "cli.code.check.out",
    contract_cli_code_check_width => "cli.code.check.width",
    contract_cli_code_check_asset => "cli.code.check.asset",
    contract_cli_media_grab => "cli.media.grab",
    contract_cli_source_apply => "cli.source.apply",
    contract_cli_docs => "cli.docs",
    contract_cli_download => "cli.download",
    contract_cli_download_audio_only => "cli.download.audio-only",
    contract_cli_download_out => "cli.download.out",
    contract_cli_export => "cli.export",
    contract_cli_export_format => "cli.export.format",
    contract_cli_export_fps => "cli.export.fps",
    contract_cli_export_res => "cli.export.res",
    contract_cli_look => "cli.look",
    contract_cli_look_at => "cli.look.at",
    contract_cli_look_compare => "cli.look.compare",
    contract_cli_look_every => "cli.look.every",
    contract_cli_look_format => "cli.look.format",
    contract_cli_look_out => "cli.look.out",
    contract_cli_look_range => "cli.look.range",
    contract_cli_look_reference => "cli.look.reference",
    contract_cli_look_sheet => "cli.look.sheet",
    contract_cli_look_stats => "cli.look.stats",
    contract_cli_look_width => "cli.look.width",
    contract_cli_media => "cli.media",
    contract_cli_media_ls => "cli.media.ls",
    contract_cli_media_list => "cli.media.list",
    contract_cli_media_add => "cli.media.add",
    contract_cli_media_add_audio_only => "cli.media.add.audio-only",
    contract_cli_media_filmstrip => "cli.media.filmstrip",
    contract_cli_media_filmstrip_columns => "cli.media.filmstrip.columns",
    contract_cli_media_filmstrip_count => "cli.media.filmstrip.count",
    contract_cli_media_filmstrip_every => "cli.media.filmstrip.every",
    contract_cli_media_filmstrip_out => "cli.media.filmstrip.out",
    contract_cli_media_grab_at => "cli.media.grab.at",
    contract_cli_media_grab_out => "cli.media.grab.out",
    contract_cli_media_grab_width => "cli.media.grab.width",
    contract_cli_media_probe => "cli.media.probe",
    contract_cli_media_relink => "cli.media.relink",
    contract_cli_media_rm => "cli.media.rm",
    contract_cli_media_remove => "cli.media.remove",
    contract_cli_media_scenes => "cli.media.scenes",
    contract_cli_media_scenes_threshold => "cli.media.scenes.threshold",
    contract_cli_preview => "cli.preview",
    contract_cli_preview_out => "cli.preview.out",
    contract_cli_project => "cli.project",
    contract_cli_project_list => "cli.project.list",
    contract_cli_project_ls => "cli.project.ls",
    contract_cli_project_remove => "cli.project.remove",
    contract_cli_root_json => "cli.root.json",
    contract_cli_skills => "cli.skills",
    contract_cli_skills_install => "cli.skills.install",
    contract_cli_source => "cli.source",
    contract_cli_source_print => "cli.source.print",
    contract_cli_source_check => "cli.source.check",
    contract_cli_source_check_prefer => "cli.source.check.prefer",
    contract_cli_source_apply_prefer => "cli.source.apply.prefer",
    contract_cli_source_check_eval => "cli.source.check.eval",
    contract_cli_source_apply_eval => "cli.source.apply.eval",
    contract_cli_verify => "cli.verify",
}

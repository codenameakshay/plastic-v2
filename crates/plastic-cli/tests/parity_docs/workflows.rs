use super::support::{
    self, Fixture, HttpFixture, assert_fields, ffprobe, parse_json, passed, png_pixels, run,
};
#[path = "scene.rs"]
mod scene;
#[path = "reframe.rs"]
mod reframe;
#[path = "verify.rs"]
mod verify;
#[path = "batch_b2_motion.rs"]
mod batch_b2_motion;
#[path = "batch_b2_color.rs"]
mod batch_b2_color;
#[path = "batch_b2_code.rs"]
mod batch_b2_code;
#[path = "batch_b2_source.rs"]
mod batch_b2_source;
#[cfg(target_os = "macos")]
#[path = "n2_occlusion.rs"]
mod n2_occlusion;
#[path = "n2_shader.rs"]
mod n2_shader;
#[path = "n2_skill.rs"]
mod n2_skill;
#[cfg(target_os = "macos")]
#[path = "n2_audio_reuse.rs"]
mod n2_audio_reuse;
#[path = "n2_scene.rs"]
mod n2_scene;
#[path = "n8_docs_scenes.rs"]
mod n8_docs_scenes;
#[path = "n10_docs_scenes.rs"]
mod n10_docs_scenes;
#[cfg(target_os = "macos")]
#[path = "n10_docs_audio.rs"]
mod n10_docs_audio;
#[path = "n8_docs_skill.rs"]
mod n8_docs_skill;
#[cfg(target_os = "macos")]
#[path = "n8_docs_audio.rs"]
mod n8_docs_audio;
#[cfg(target_os = "macos")]
#[path = "n8_docs_occlusion.rs"]
mod n8_docs_occlusion;
#[allow(dead_code)]
#[path = "../parity_media/expected.rs"]
mod expected;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::process::{Command, Output};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::os::unix::fs::PermissionsExt;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

struct Example<'a> {
    args: Vec<&'a str>,
    redirect: Option<&'a str>,
}

impl<'a> Example<'a> {
    fn parse(line: &'a str) -> Self {
        let (line, redirect) = line
            .split_once(" > ")
            .map_or((line, None), |(line, file)| (line, Some(file)));
        let line = line
            .strip_prefix("plastic ")
            .expect("expected a Plastic command");
        let mut args = Vec::new();
        let mut rest = line.trim();
        while !rest.is_empty() {
            let (word, tail) = if rest.starts_with(['"', '\'']) {
                rest[1..]
                    .split_once(rest.as_bytes()[0] as char)
                    .expect("unclosed quote")
            } else {
                rest.split_once(char::is_whitespace).unwrap_or((rest, ""))
            };
            args.push(match word {
                "./demo.plastic" | "./edit.plastic" => "$project",
                _ => word,
            });
            rest = tail.trim_start();
        }
        Self { args, redirect }
    }

    fn json(&self, f: &Fixture) -> Value {
        parse_json(&passed(self.output(f, str::to_owned)))
    }

    fn output(&self, f: &Fixture, bind: impl Fn(&str) -> String) -> Output {
        assert!(self.redirect.is_none(), "use redirect() for shell output");
        let args: Vec<_> = self.args.iter().map(|arg| bind(arg)).collect();
        let mut argv: Vec<_> = args.iter().map(String::as_str).collect();
        if !argv.contains(&"--json") {
            argv.insert(0, "--json");
        }
        f.output(&argv, None)
    }

    fn redirect(&self, f: &Fixture) {
        let path = self.redirect.expect("expected a file redirection");
        assert_eq!(path, "timeline.tsx");
        f.write(path, &passed(f.output(&self.args, None)));
    }
}

fn section<'a>(body: &'a str, heading: &str) -> &'a str {
    body.split_once(&format!("\n## {heading}\n"))
        .unwrap_or_else(|| panic!("missing heading {heading}"))
        .1
        .split("\n## ")
        .next()
        .unwrap()
}

fn commands<'a, const N: usize>(body: &'a str) -> [Example<'a>; N] {
    let (_, rest) = body.split_once("```sh\n").expect("missing shell example");
    let (block, _) = rest.split_once("\n```").expect("missing closing fence");
    block
        .lines()
        .map(Example::parse)
        .collect::<Vec<_>>()
        .try_into()
        .unwrap_or_else(|_| panic!("expected {N} commands in {block}"))
}

fn doc(f: &Fixture, topic: &str) -> String {
    let body = passed(f.output(&["docs", topic], None));
    if let Some(contract) = super::topics().get(topic) {
        super::assert_guide_quotes(topic, contract, &body);
    }
    body
}

#[test]
fn n2_cli_serves_the_six_changed_guides_byte_for_byte() {
    let f = Fixture::new();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../skills/plastic");
    for (topic, path) in [
        ("skill", "SKILL.md"),
        ("shader", "commands/shader.md"),
        ("3d-scenes", "techniques/3d-scenes.md"),
        ("3d-scene-templates", "techniques/3d-scene-templates.md"),
        ("audio-reuse", "techniques/audio-reuse.md"),
        ("behind-subject-compositing", "techniques/behind-subject-compositing.md"),
    ] {
        let output = f.output(&["docs", topic], None);
        assert!(output.status.success(), "{topic}: {output:?}");
        assert!(output.stdout == fs::read(root.join(path)).unwrap(), "{topic} differs from {path}");
    }
}

fn title(f: &Fixture, expected: &str) {
    assert_eq!(
        f.source()["project"]["tracks"][0]["items"][0]["text"],
        expected
    );
}

#[test]
fn doc_app_context_reports_a_closed_project_without_opening_it() {
    let f = Fixture::new();
    let body = doc(&f, "app");
    let shell = body.split_once("```sh\n").unwrap().1.split_once("\n```").unwrap().0;
    let front_context = shell.lines().find(|line| *line == "plastic app context").unwrap();
    let parsed = Example::parse(front_context);
    let swift_dir = f.path("bin");
    fs::create_dir_all(&swift_dir).unwrap();
    let swift = f.path("bin/swift");
    let windows = f.path("windows.json");
    fs::write(&windows, "[]\n").unwrap();
    fs::write(&swift, "#!/bin/sh\nset -eu\ntest \"$2\" = list\ncat \"$WINDOWS_JSON\"\n").unwrap();
    let mut permissions = fs::metadata(&swift).unwrap().permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(&swift, permissions).unwrap();
    let path = std::env::join_paths(std::iter::once(swift_dir)
        .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())))
        .unwrap();
    let mut command = f.command();
    command.env("PATH", &path).env("WINDOWS_JSON", &windows).arg("--json").args(&parsed.args);
    let front = parse_json(&passed(run(&mut command, None)));
    assert_eq!(front, json!({"running":false,"windows":[]}));

    // Negative control: the same untargeted branch must recognize a published live window.
    let pid = std::process::id();
    f.write("library/demo.plastic/.plastic/app.json", &json!({"pid":pid}).to_string());
    fs::write(&windows, json!([{"pid":pid,"project":f.project.clone()}]).to_string()).unwrap();
    let mut command = f.command();
    command.env("PATH", &path).env("WINDOWS_JSON", &windows).arg("--json").args(&parsed.args);
    let open = parse_json(&passed(run(&mut command, None)));
    assert_eq!(open["running"], true);
    assert_eq!(open["windows"].as_array().unwrap().len(), 1, "{open}");
    fs::remove_file(f.project.join(".plastic/app.json")).unwrap();

    let [context] = commands(section(&body, "Check a specific project without opening it"));
    let before = f.source();
    assert_eq!(context.json(&f), json!({"running":false, "project":f.project}));
    assert_eq!(f.source(), before);
    assert!(!f.project.join(".plastic/app.json").exists());
}

#[test]
fn doc_source_checks_a_conflict_and_applies_the_other_item() {
    let f = Fixture::new();
    let body = doc(&f, "source");
    super::prepare(&f, &super::command_examples(&body));
    let [print, page, check, apply] = commands(&body);
    print.redirect(&f);
    let baseline = fs::read_to_string(f.path("timeline.tsx")).unwrap();
    let rev = baseline.lines().find_map(|line| line.strip_prefix("// plastic:rev ")).unwrap();
    let page = page.json(&f);
    assert_eq!(page["from"], 20);
    assert_eq!(page["source"], baseline.split_inclusive('\n').skip(19).take(40).collect::<String>());
    assert_eq!(page["revision"], rev);
    let candidate = baseline.replacen("textContent=\"Parity title\"", "textContent=\"File title\"", 1)
        .replace("id=\"clip\"", "id=\"clip\" zIndex={2}");
    assert_ne!(candidate, baseline);
    f.write("timeline.tsx", &candidate);
    let saved = f.source();
    assert_eq!(check.json(&f)["ops"].as_array().unwrap().len(), 2);
    assert_eq!(f.source(), saved);

    f.set_title("Editor title");
    let intervening = f.source();
    let stale = apply.output(&f, |arg| if arg == "0123456789ab" { rev } else { arg }.to_owned());
    assert_eq!(stale.status.code(), Some(1), "{stale:?}");
    assert_eq!(f.source(), intervening);
    let [check, apply] = commands(section(&body, "Keep the editor's change in a conflict"));
    let checked = check.json(&f);
    assert_eq!(checked["conflicts"].as_array().unwrap().len(), 1, "{checked}");
    assert_eq!(f.source(), intervening);
    let applied = apply.json(&f);
    assert_eq!(applied["applied"], true, "{applied}");
    assert_eq!(applied["conflicts"].as_array().unwrap().len(), 1, "{applied}");
    title(&f, "Editor title");
    assert_eq!(f.source()["project"]["tracks"][1]["items"][0]["z_index"], 2.0);
}

#[test]
fn doc_source_applies_escapes_and_round_trips_an_extra_attribute() {
    let f = Fixture::new();
    let body = doc(&f, "source");
    let guide = section(&body, "Keep literal text and extra attributes");
    let [apply, print, round_trip] = commands(guide);
    f.write("literal.tsx", &super::code_example(guide, "literal.tsx").unwrap());
    let applied = apply.json(&f);
    let warnings = applied["diagnostics"].as_array().unwrap();
    assert_eq!(warnings.iter().filter(|d| d["message"].as_str().is_some_and(|m| m.contains("literal-escape"))).count(), 1, "{applied}");
    let saved = f.source();
    let items = &saved["project"]["tracks"][0]["items"];
    assert_eq!(items[0]["text"], r"First\nSecond");
    assert_eq!(items[1]["text"], "First\nSecond");
    assert!(items[0].to_string().contains("extraNote"), "{items}");
    print.redirect(&f);
    let printed = fs::read_to_string(f.path("timeline.tsx")).unwrap();
    assert!(printed.contains("extraNote") && printed.contains("review"), "{printed}");
    assert_eq!(round_trip.json(&f)["ops"], json!([]));
    assert_eq!(f.source(), saved);
}

fn solid_png(f: &Fixture, name: &str, color: [u8; 3]) {
    let mut encoder = png::Encoder::new(File::create(f.path(name)).unwrap(), 160, 90);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().unwrap().write_image_data(&color.repeat(160 * 90)).unwrap();
}

#[test]
fn doc_source_check_fits_a_reference_without_writing() {
    let f = Fixture::new();
    let body = doc(&f, "source");
    let guide = section(&body, "Fit a reference grade during source apply");
    let [check, apply, print] = commands(guide);
    let shot = [
        [180, 30, 45],
        [70, 169, 70],
        [70, 139, 179],
        [133, 85, 186],
        [90; 3],
    ];
    let reference = [
        [185, 56, 35],
        [55, 169, 70],
        [93, 152, 179],
        [124, 95, 186],
        [90; 3],
    ];
    batch_b2_color::swatches(&f, "shot.png", &shot);
    batch_b2_color::swatches(&f, "reference.png", &reference);
    let example = super::code_example(guide, "match.tsx").unwrap();
    f.write("match.tsx", &example);
    let saved = f.source();
    let history = f.json(&["history", "$project"]);
    let checked = check.json(&f);
    assert_eq!(checked["ok"], true, "{checked}");
    let fit = &checked["matched"][0];
    assert_eq!(fit["item"], "shot", "{fit}");
    assert!(
        fit["distance_after"].as_f64().unwrap() < fit["distance_before"].as_f64().unwrap(),
        "{fit}"
    );
    assert_eq!(f.source(), saved);
    assert_eq!(f.json(&["history", "$project"]), history);
    let applied = apply.json(&f);
    assert_eq!(applied["applied"], true, "{applied}");
    assert_eq!(applied["matched"], checked["matched"]);
    print.redirect(&f);
    let printed = fs::read_to_string(f.path("timeline.tsx")).unwrap();
    assert!(!printed.contains("reference.png"), "{printed}");
    let tsx = plastic_core::tsx::parse(&printed).unwrap();
    let grade = &tsx.root.children[0].children[0].props["colorGrade"];
    assert!(grade["wheels"].is_object(), "{grade}");
    for field in ["hueVsSat", "hueVsHue"] {
        let curve = &grade["curves"][field];
        assert!(
            curve.as_array().is_some_and(|points| {
                points.iter().any(|point| {
                    point[1].as_f64().is_some_and(|offset| offset.abs() > 0.001)
                })
            }),
            "the printed grade has no fitted {field} offsets: {curve}"
        );
    }

    let fitted = f.source();
    assert_eq!(fitted["project"]["media"].as_object().unwrap().len(), 2);
    fs::rename(f.path("reference.png"), f.path("offline.png")).unwrap();
    assert_fields(
        &f.json(&["source", "apply", "$project", "timeline.tsx"]),
        &json!({"/applied": false, "/ops": [], "/conflicts": []}),
    );
    assert_eq!(f.source(), fitted);
    let render = |out| {
        let report = f.json(&["look", "$project", "--at", "1", "--width", "160", "--out", out]);
        let (w, h, pixels) = frame_pixels(&f, &report, 0);
        assert_eq!((w, h), (160, 90));
        pixels
    };
    let with_hues = render("with-hues");
    let apply_curves = |grade: &Value| {
        let edited = example.replace(
            r#"colorGrade={{match:{reference:"./reference.png",strength:0.8}}}"#,
            &format!("colorGrade={{{grade}}}"),
        );
        assert_ne!(edited, example);
        f.write("edited.tsx", &edited);
        let result = f.json(&["source", "apply", "$project", "edited.tsx"]);
        assert_eq!(result["applied"], true, "{result}");
    };
    let mut edited = grade.clone();
    edited["curves"]["hueVsSat"] = json!([]);
    apply_curves(&edited);
    let sat_removed = render("sat-removed");
    assert_ne!(sat_removed, with_hues);
    edited["curves"]["hueVsHue"] = json!([]);
    apply_curves(&edited);
    let without_hues = render("without-hues");
    assert_ne!(without_hues, sat_removed);
    // Import the printed source as a snapshot, not as a patch against its old revision.
    let snapshot = printed
        .lines()
        .filter(|line| !line.starts_with("// plastic:rev "))
        .collect::<Vec<_>>()
        .join("\n");
    f.write("snapshot.tsx", &snapshot);
    let replayed = f.json(&["source", "apply", "$project", "snapshot.tsx"]);
    assert_eq!(replayed["applied"], true, "{replayed}");
    assert_eq!(f.source(), fitted);
    assert_eq!(render("replayed"), with_hues);
    let patch_error = |rgba: &[u8]| {
        reference
            .iter()
            .enumerate()
            .map(|(i, patch)| {
                let offset = (45 * 160 + 16 + 32 * i) * 4;
                (0..3)
                    .map(|c| u32::from(rgba[offset + c].abs_diff(patch[c])))
                    .sum::<u32>()
            })
            .sum::<u32>()
    };
    let before = patch_error(&without_hues);
    let after = patch_error(&with_hues);
    assert!(after < before, "rendered patch error with hue curves: {before} -> {after}");
}

#[test]
fn doc_source_warns_and_holds_the_final_video_frame() {
    let f = Fixture::new();
    let body = doc(&f, "source");
    let guide = section(&body, "Hold the last video frame");
    let [check, apply, look] = commands(guide);
    f.write("hold.tsx", &super::code_example(guide, "hold.tsx").unwrap());
    let before = f.source();
    let checked = check.json(&f);
    assert_eq!(checked["ok"], true);
    assert_fields(&checked, &json!({
        "/diagnostics/0/severity":"warning",
        "/diagnostics/0/message":{"contains":"source-overrun: item extended"}
    }));
    assert_eq!(f.source(), before);
    let applied = apply.json(&f);
    assert_eq!(applied["applied"], true);
    assert_eq!(applied["diagnostics"], checked["diagnostics"]);
    let review = look.json(&f);
    let (_, _, early) = frame_pixels(&f, &review, 0);
    let (_, _, final_frame) = frame_pixels(&f, &review, 1);
    let (_, _, held) = frame_pixels(&f, &review, 2);
    assert!(early != final_frame, "fixture needs two different source frames");
    assert!(held == final_frame, "overrun must hold the last source frame");
}

#[test]
fn doc_color_grades_only_layers_below_the_active_adjustment() {
    let f = Fixture::new();
    let body = doc(&f, "color-grading");
    let guide = section(&body, "Put a grade on a timed adjustment");
    let [apply, look] = commands(guide);
    let mut encoder = png::Encoder::new(File::create(f.path("logo.png")).unwrap(), 160, 90);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut rgba = vec![0; 160 * 90 * 4];
    for y in 0..16 {
        for x in 0..16 {
            rgba[(y * 160 + x) * 4..][..4].copy_from_slice(&[255, 0, 0, 255]);
        }
    }
    encoder.write_header().unwrap().write_image_data(&rgba).unwrap();
    f.write("adjustment.tsx", &super::code_example(guide, "adjustment.tsx").unwrap());
    assert_eq!(apply.json(&f)["applied"], true);
    let review = look.json(&f);
    for (i, time) in [0.5, 1.5, 2.5].into_iter().enumerate() {
        let row = &review["frames"][i];
        assert_eq!(row["at"], time);
        let (w, h, pixels) = frame_pixels(&f, &review, i);
        assert_eq!((w, h), (160, 90));
        assert_eq!(&pixels[(8 * 160 + 8) * 4..][..4], &[255, 0, 0, 255]);
        let base = png_pixels(&fs::read(f.path(row["before"].as_str().unwrap())).unwrap()).2;
        if i == 1 {
            assert_ne!(pixels, base);
            assert!(pixels.as_chunks::<4>().0.iter().skip(160 * 17).all(|p|
                p[0].abs_diff(p[1]) <= 1 && p[1].abs_diff(p[2]) <= 1
            ), "the picture below the adjustment must be monochrome");
            assert!(base.as_chunks::<4>().0.iter().skip(160 * 17).any(|p| p[0].abs_diff(p[2]) > 50));
        } else {
            assert_eq!(pixels, base);
        }
    }
}

#[test]
fn doc_color_fits_and_applies_the_reference_grade() {
    let f = Fixture::new();
    let body = doc(&f, "color-grading");
    assert_reference_grade(&f, &body);
}

fn assert_reference_grade(f: &Fixture, body: &str) {
    let [before, draft, apply, after] = commands(section(body, "Fit a reference grade"));
    passed(run(Command::new("ffmpeg").args([
        "-nostdin", "-v", "error", "-f", "lavfi", "-i",
        "color=0x567b9e:s=160x90:r=12:d=13,drawbox=x=8:y=8:w=24:h=24:color=0xc3d3ee:t=fill",
        "-c:v", "libx264", "-threads", "1",
    ]).arg(f.path("tint.mp4")), None));
    passed(run(Command::new("ffmpeg").args([
        "-nostdin", "-v", "error", "-f", "lavfi", "-i",
        "color=0xa18474:s=160x90,drawbox=x=8:y=8:w=24:h=24:color=0xefd9bc:t=fill",
        "-frames:v", "1", "-threads", "1",
    ]).arg(f.path("reference.jpg")), None));
    f.write("tint.tsx", r#"<timeline aspect="16:9"><track id="picture">
        <clip id="clip" src="./tint.mp4" start={0} end={13} />
    </track></timeline>"#);
    f.json(&["source", "apply", "$project", "tint.tsx"]);
    let saved = f.source();
    let history = f.json(&["history", "$project"]);
    let initial = before.json(f);
    assert!(f.path("before.jpg").is_file());
    let proposal = draft.json(f);
    assert_fields(&proposal, &json!({"/item":"clip","/measured_at":[9],"/applied":false}));
    assert!(proposal["distance_after"].as_f64().unwrap()
        < proposal["distance_before"].as_f64().unwrap(), "{proposal}");
    assert_eq!(f.source(), saved);
    assert_eq!(f.json(&["history", "$project"]), history);
    let result = apply.json(f);
    assert_eq!(result["applied"], true);
    assert_eq!(result["sliders"], proposal["sliders"]);
    assert_eq!(f.source()["project"]["media"], saved["project"]["media"]);
    let graded = after.json(f);
    assert!(f.path("after.jpg").is_file());
    let reference = decode_file(f.path("reference.jpg"), "0", "null", "1", "rgb24");
    for (i, at) in [4.0, 9.0, 12.0].into_iter().enumerate() {
        assert_eq!(initial["frames"][i]["at"], at);
        assert_eq!(graded["frames"][i]["at"], at);
        let (w, h, original) = frame_pixels(f, &initial, i);
        let (new_w, new_h, matched) = frame_pixels(f, &graded, i);
        assert_eq!((w, h, new_w, new_h), (160, 90, 160, 90));
        for index in [45 * 160 + 80, 20 * 160 + 20] {
            let error = |rgba: &[u8]| (0..3)
                .map(|channel| u32::from(rgba[4 * index + channel].abs_diff(reference[3 * index + channel])))
                .sum::<u32>();
            assert!(error(&matched) < error(&original), "color did not improve at {at}s, pixel {index}");
        }
    }
}

#[test]
fn doc_color_applies_a_file_lut_at_half_intensity() {
    let f = Fixture::new();
    let body = doc(&f, "color-grading");
    let guide = section(&body, "Apply a LUT from a file");
    let [check, apply, look] = commands(guide);
    let source = super::code_example(guide, "lut.tsx").unwrap();
    solid_png(&f, "shot.png", [40, 80, 160]);
    let cube = format!("LUT_3D_SIZE 2\n{}", "0 0 0\n".repeat(8));
    f.write("look.cube", &cube);
    f.write("lut.tsx", &source);
    let before = f.source();
    let checked = check.json(&f);
    assert_fields(&checked, &json!({"/ok":true,"/would_import_luts":{"len":1},"/would_import_luts/0/source":f.path("look.cube")}));
    let path = checked["would_import_luts"][0]["path"].as_str().unwrap();
    assert!(path.starts_with("luts/") && path.ends_with(".cube"), "{path}");
    assert!(!f.project.join("luts").exists());
    assert_eq!(f.source(), before);
    let applied = apply.json(&f);
    assert_eq!(applied["applied"], true);
    assert_eq!(applied["imported_luts"], checked["would_import_luts"]);
    assert_eq!(fs::read_to_string(f.project.join(path)).unwrap(), cube);
    fs::rename(f.path("look.cube"), f.path("offline.cube")).unwrap();
    let frames = look.json(&f);
    assert_eq!(frames["sheet"], "lut-review.png");
    for (i, expected) in [[40_u8, 80, 160], [20, 40, 80]].into_iter().enumerate() {
        let (w, h, pixels) = frame_pixels(&f, &frames, i);
        let offset = ((w * (h / 2) + w / 2) * 4) as usize;
        let pixel = &pixels[offset..offset + 4];
        assert!(pixel[..3].iter().zip(expected).all(|(&p, v)| p.abs_diff(v) <= 2), "{pixel:?}");
        assert_eq!(pixel[3], 255);
    }
    let moved = f.path("moved.plastic");
    fs::rename(&f.project, &moved).unwrap();
    let moved_frames = f.json(&["look", "moved.plastic", "--at", "1.5", "--width", "160", "--out", "moved-half"]);
    let (w, h, pixels) = frame_pixels(&f, &moved_frames, 0);
    let offset = ((w * (h / 2) + w / 2) * 4) as usize;
    let pixel = &pixels[offset..offset + 4];
    assert!(pixel.iter().zip([20, 40, 80, 255]).all(|(&p, v)| p.abs_diff(v) <= 2), "{pixel:?}");
    f.write("lut.tsx", &source.replace("./look.cube", path).replace("intensity:0.5", "intensity:1"));
    let report = f.json(&["source", "apply", "moved.plastic", "lut.tsx"]);
    assert_fields(&report, &json!({"/applied":true,"/imported_luts":{"len":0}}));
    let graded = f.json(&["look", "moved.plastic", "--at", "1.5", "--width", "160", "--out", "relocated"]);
    let (w, h, pixels) = frame_pixels(&f, &graded, 0);
    let offset = ((w * (h / 2) + w / 2) * 4) as usize;
    assert_eq!(&pixels[offset..offset + 4], [0, 0, 0, 255]);
}

fn lut_source(f: &Fixture, file: &str) {
    f.write("lut-review.tsx", &format!(r#"<timeline aspect="16:9">
        <track id="picture"><clip id="graded" src="source" start={{0}} end={{3}}
        colorGrade={{{{lut:{{file:{}}}}}}} /></track></timeline>"#, json!(file)));
}

fn lut_rejected(f: &Fixture, operation: &str, reason: &str) {
    let out = f.output(&["source", operation, "$project", "lut-review.tsx"], None);
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success() && err.contains(reason), "{operation}: {err}\n{}", String::from_utf8_lossy(&out.stdout));
}

#[test]
fn doc_color_checks_lut_destination_collisions_before_apply() {
    let f = Fixture::new();
    let cube = format!("LUT_3D_SIZE 2\n{}", "0 0 0\n".repeat(8));
    let different = format!("LUT_3D_SIZE 2\n{}", "1 1 1\n".repeat(8));
    f.write("first/look.cube", &cube);
    f.write("second/look.cube", &different);
    lut_source(&f, "first/look.cube");
    let check = f.json(&["source", "check", "$project", "lut-review.tsx"]);
    let path = check["would_import_luts"][0]["path"].as_str().unwrap();
    let dest = f.project.join(path);
    fs::create_dir(dest.parent().unwrap()).unwrap();
    fs::write(&dest, &different).unwrap();
    let before = f.source();
    lut_rejected(&f, "check", "LUT already exists with different contents");
    lut_rejected(&f, "apply", "LUT already exists with different contents");
    assert_eq!(fs::read_to_string(&dest).unwrap(), different);
    assert_eq!(f.source(), before);
    fs::write(&dest, &cube).unwrap();
    let first = f.json(&["source", "apply", "$project", "lut-review.tsx"]);
    assert_eq!(first["imported_luts"][0]["path"], path);
    lut_source(&f, "second/look.cube");
    let second = f.json(&["source", "apply", "$project", "lut-review.tsx"]);
    let second_path = second["imported_luts"][0]["path"].as_str().unwrap();
    assert_ne!(path, second_path);
    assert_eq!(fs::read_to_string(f.project.join(second_path)).unwrap(), different);
    assert_eq!(fs::read_to_string(&dest).unwrap(), cube);
}

#[test]
fn doc_color_rejects_lut_paths_outside_the_bundle_folder() {
    let f = Fixture::new();
    let luts = f.project.join("luts");
    fs::create_dir(&luts).unwrap();
    let cube = format!("LUT_3D_SIZE 2\n{}", "0 0 0\n".repeat(8));
    fs::write(luts.join("look.cube"), &cube).unwrap();
    fs::write(f.project.join("outside.cube"), &cube).unwrap();
    std::os::unix::fs::symlink("../outside.cube", luts.join("link.cube")).unwrap();
    f.write("bad.cube", "LUT_3D_SIZE 2\n0 0 0\n");
    let before = f.source();
    for (path, reason) in [
        ("luts/../luts/look.cube", "LUT path must name a regular file"),
        ("luts/../outside.cube", "LUT path must name a regular file"),
        ("luts/link.cube", "LUT path must name a regular file"),
        ("luts/missing.cube", "read LUT"),
        ("bad.cube", "LUT"),
    ] {
        lut_source(&f, path);
        lut_rejected(&f, "check", reason);
        lut_rejected(&f, "apply", reason);
    }
    assert_eq!(f.source(), before);
    assert_eq!(fs::read_dir(&luts).unwrap().count(), 2);
}

#[test]
fn doc_source_z_index_overrides_track_order_in_rendered_frames() {
    let f = Fixture::new();
    let body = doc(&f, "source");
    let guide = section(&body, "Draw one layer in front of another");
    let [apply, look] = commands(guide);
    f.write("stack.tsx", &super::code_example(guide, "stack.tsx").unwrap());
    solid_png(&f, "red.png", [255, 0, 0]);
    solid_png(&f, "blue.png", [0, 0, 255]);
    assert_eq!(apply.json(&f)["applied"], true);
    let report = look.json(&f);
    for (i, (at, rgb)) in [(0.5, [255, 0, 0]), (1.5, [0, 0, 255])].into_iter().enumerate() {
        assert_eq!(report["frames"][i]["at"], at);
        let (w, h, pixels) = frame_pixels(&f, &report, i);
        assert_eq!((w, h), (160, 90));
        assert_eq!(pixels[(45 * 160 + 80) * 4..][..3], rgb);
    }
}

#[test]
fn doc_source_pending_item_is_reported_and_blocks_export() {
    let f = Fixture::new();
    let body = doc(&f, "source");
    let guide = section(&body, "Fill a placeholder before export");
    let [apply, verify, export] = commands(guide);
    let placeholder = super::code_example(guide, "placeholder.tsx").unwrap();
    f.write("placeholder.tsx", &placeholder);
    assert_eq!(apply.json(&f)["applied"], true);
    let saved = f.source();
    let out = verify.output(&f, str::to_owned);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let report = parse_json(&String::from_utf8(out.stdout).unwrap());
    assert!(report["findings"].as_array().unwrap().iter().any(|finding|
        finding["item"] == "opening" && finding["message"].as_str().unwrap().contains("blocks export")
    ), "{report}");
    let out = export.output(&f, str::to_owned);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(String::from_utf8_lossy(&out.stderr).contains("pending placeholder(s) block export: opening"), "{out:?}");
    assert!(!f.path("opening.mp4").exists());
    assert_eq!(f.source(), saved);

    f.write("placeholder.tsx", &placeholder.replace(" pending", " textContent=\"Ready\""));
    assert_eq!(apply.json(&f)["applied"], true);
    let source = f.source();
    assert_eq!(source["project"]["tracks"][0]["items"][0]["id"], "opening");
    assert_eq!(verify.json(&f)["ok"], true);
    export.json(&f);
    assert_eq!(ffprobe(&f.path("opening.mp4"))["streams"][0]["duration"], "1.000000");
}

#[test]
fn doc_history_runs_undo_and_restores_the_new_revision() {
    let f = Fixture::new();
    f.set_title("Review title");
    let body = doc(&f, "history");
    let guide = section(&body, "Undo a change");
    let [history, undo, history_after, redo] = commands(guide);
    let before = history.json(&f);
    let rev = &before["revisions"][0];
    assert_fields(
        rev,
        &json!({"/label":"set title","/items":2,"/duration_secs":3}),
    );
    assert!(rev["at_unix_ms"].as_u64().unwrap() >= 1_700_000_000_000);
    assert!(rev["rev"].as_u64().unwrap() > before["revisions"][1]["rev"].as_u64().unwrap());

    undo.json(&f);
    title(&f, "Parity title");
    let after = history_after.json(&f);
    assert_eq!(after["revisions"][0]["label"], "before undo");
    assert_eq!(after["revisions"][1], *rev);
    redo.json(&f);
    title(&f, "Review title");

    let (_, second_block) = guide.split_once("\n```\n").unwrap();
    let [targeted] = commands(second_block);
    let target = rev["rev"].as_u64().unwrap().to_string();
    let out = targeted.output(&f, |arg| {
        if arg == "1700000000000" {
            target.clone()
        } else {
            arg.to_owned()
        }
    });
    assert_eq!(parse_json(&passed(out))["restored"], rev["rev"]);
    title(&f, "Parity title");
}

#[test]
fn doc_project_imports_premiere_with_separate_linked_cuts_and_issue_report() {
    use plastic_core::model::{Content, Project};
    let f = Fixture::new();
    assert!(doc(&f, "project").contains("[Import a native Premiere project](premiere.md)"));
    let body = doc(&f, "premiere");
    let [import] = commands(&body);
    let xml = include_str!("../fixtures/premiere-linked-edit.xml");
    f.write("edit.prproj", xml);
    fs::create_dir(f.path("media")).unwrap();
    let recording = f.path("media/linked.mov");
    fs::copy(f.path("clip.mp4"), &recording).unwrap();
    let report = import.json(&f);
    assert_eq!(report["name"], "Main Edit");
    assert_eq!(report["sequence"], "primary");
    assert_eq!(report["items"], 2);
    let issues = report["issues"].as_array().unwrap();
    for (skipped, detail) in [
        (true, "nested sequences"),
        (true, "Title"),
        (false, "AE.ADBE Unported"),
    ] {
        assert!(issues.iter().any(|issue| issue["skipped"] == skipped
            && issue["detail"].as_str().unwrap().contains(detail)), "{report}");
    }
    let p = Project::load(&f.path("imported.plastic")).unwrap();
    let picture = &p.tracks[0].items[0];
    let audio = &p.tracks[2].items[0];
    assert_eq!((picture.start.secs(), picture.end.secs()), (1.0, 4.0));
    assert_eq!((audio.start.secs(), audio.end.secs()), (0.5, 4.5));
    let Content::Video { media, src_in, speed, look, audio: None, .. } = &picture.content
        else { panic!("{picture:?}") };
    assert_eq!((src_in.secs(), speed.source_end.unwrap().secs(), look.crop.left), (2.0, 5.0, 12.5));
    assert_eq!(look.transition_in.as_ref().unwrap().duration.unwrap().secs(), 0.25);
    assert_eq!(p.media[media].path, recording);
    let Content::Audio { media, src_in, speed, gain } = &audio.content
        else { panic!("{audio:?}") };
    assert_eq!((src_in.secs(), speed.source_end.unwrap().secs(), gain.volume), (1.5, 5.5, 80));
    assert_eq!((gain.fade_in.unwrap().secs(), gain.fade_out.unwrap().secs()), (0.25, 0.5));
    assert_eq!(p.media[media].path, recording);
    assert_eq!(fs::read_to_string(f.path("edit.prproj")).unwrap(), xml);
}

#[test]
fn doc_history_unchanged_save_keeps_revision_list() {
    let f = Fixture::new();
    f.set_title("A saved change");
    let body = doc(&f, "history");
    let [history, print, apply, history_after] = commands(section(&body, "Save without changes"));
    let before = history.json(&f);
    assert_eq!(before["revisions"][0]["label"], "set title");
    print.redirect(&f);
    assert_fields(&apply.json(&f), &json!({"/applied":false,"/ops":[]}));
    assert_eq!(history_after.json(&f), before);
    title(&f, "A saved change");
}

#[test]
fn doc_history_keeps_the_latest_twenty_saves() {
    let f = Fixture::new();
    let body = doc(&f, "history");
    assert!(body.contains("History lists up to 20 previous saved states"));
    let [history, ..] = commands::<4>(section(&body, "Undo a change"));
    for i in 0..52 {
        f.set_title(&format!("Saved title {i}"));
    }
    let report = history.json(&f);
    let rows = report["revisions"].as_array().unwrap();
    assert_eq!(rows.len(), 20);
    for pair in rows.windows(2) {
        assert!(pair[0]["rev"].as_u64().unwrap() > pair[1]["rev"].as_u64().unwrap());
    }
    let rev = rows[19]["rev"].as_u64().unwrap().to_string();
    f.json(&["undo", "$project", &rev]);
    title(&f, "Saved title 31");
}

fn preview_media(path: &std::path::Path, duration: &str) {
    assert_fields(
        &ffprobe(path),
        &json!({
            "/streams/0/codec_name":"h264", "/streams/0/height":720,
            "/streams/0/r_frame_rate":"30/1", "/streams/0/duration":duration,
            "/streams/1/codec_name":"aac"
        }),
    );
}

fn assert_range_picture(f: &Fixture, output: &str) {
    // At 0.75 seconds into the requested range, the source has crossed
    // the 1.5 s hard cut. A same-length clip from zero has not.
    let pixel = |path, at| {
        decode_file(path, at, "scale=160:90,crop=2:2:0:0", "1", "rgb24")
    };
    let expected = pixel(f.path("clip.mp4"), "1.75");
    let wrong = pixel(f.path("clip.mp4"), "0.75");
    let actual = pixel(f.path(output), "0.75");
    assert_eq!(actual.len(), 12, "{output}");
    let distance = |a: &[u8], b: &[u8]| -> u32 {
        a.iter().zip(b).map(|(&x, &y)| u32::from(x.abs_diff(y))).sum()
    };
    assert!(distance(&expected, &wrong) > 2000, "fixture must distinguish the two starts");
    assert!(distance(&actual, &expected) < 160, "{output}: {actual:?} != {expected:?}");
}

#[test]
fn doc_preview_replaces_a_playable_full_edit_with_a_range() {
    let f = Fixture::new();
    let body = doc(&f, "preview");
    let [full, range] = commands(section(&body, "Preview a range and the full edit"));
    assert_fields(
        &full.json(&f),
        &json!({
            "/out":"review.mp4", "/segments":2, "/rendered":2, "/reused":0
        }),
    );
    let path = f.path("review.mp4");
    preview_media(&path, "3.000000");
    let old = fs::read(&path).unwrap();
    let mut player = File::open(&path).unwrap();
    let (output, observed_replacement) = thread::scope(|scope| {
        let render = scope.spawn(|| range.output(&f, str::to_owned));
        let mut replacement = None;
        while !render.is_finished() {
            let public = fs::read(&path).expect("review.mp4 disappeared during replacement");
            if public != old {
                if let Some(previous) = &replacement {
                    assert!(
                        &public == previous,
                        "review.mp4 exposed multiple replacements during publication"
                    );
                } else {
                    replacement = Some(public);
                }
            }
            thread::sleep(Duration::from_millis(5));
        }
        (render.join().unwrap(), replacement)
    });
    assert_eq!(parse_json(&passed(output))["out"], "review.mp4");
    preview_media(&path, "1.500000");
    assert_range_picture(&f, "review.mp4");
    let new = fs::read(&path).unwrap();
    assert!(new != old, "review.mp4 was not replaced");
    if let Some(observed) = observed_replacement {
        assert!(observed == new, "review.mp4 exposed an unfinished replacement");
    }
    let mut still_open = Vec::new();
    player.read_to_end(&mut still_open).unwrap();
    assert_eq!(
        still_open, old,
        "preview modified the file a player already had open"
    );
}

#[test]
fn doc_preview_reuses_unchanged_and_undone_segments() {
    let f = Fixture::new();
    let body = doc(&f, "preview");
    let [preview, edit, edited_preview, undo, restored_preview] =
        commands(section(&body, "Review, edit, and undo"));
    let first = preview.json(&f);
    let out = f.project.join(".plastic/preview.mp4");
    assert_eq!(first["out"], out.to_str().unwrap());
    assert_eq!(first["rendered"], 2);
    let before = fs::read(&out).unwrap();
    edit.json(&f);
    title(&f, "New title");
    assert_fields(
        &edited_preview.json(&f),
        &json!({"/rendered":1,"/reused":1}),
    );
    assert_ne!(fs::read(&out).unwrap(), before);
    undo.json(&f);
    title(&f, "Parity title");
    assert_fields(
        &restored_preview.json(&f),
        &json!({"/rendered":0,"/reused":2}),
    );
    assert_eq!(fs::read(&out).unwrap(), before);
}

#[test]
fn doc_preview_skips_pending_items_without_changing_timing() {
    let f = Fixture::new();
    let body = doc(&f, "preview");
    let guide = section(&body, "Review an edit with a placeholder");
    let [apply, preview] = commands(guide);
    f.write("pending-review.tsx", &super::code_example(guide, "pending-review.tsx").unwrap());
    assert_eq!(apply.json(&f)["pending"], 1);
    let before = f.source();
    assert_eq!(preview.json(&f)["out"], "pending-review.mp4");
    let path = f.path("pending-review.mp4");
    preview_media(&path, "2.000000");
    let blank = decode_file(path.clone(), "0.5", "scale=160:90", "1", "gray");
    let ready = decode_file(path, "1.5", "scale=160:90", "1", "gray");
    assert_eq!(blank.len(), 160 * 90);
    assert!(blank.iter().all(|&px| px <= 3), "pending title leaked into preview");
    assert!(ready.iter().filter(|&&px| px > 32).count() > 1000, "ready picture is missing");
    assert_eq!(f.source(), before);
}

#[test]
fn doc_export_writes_the_documented_containers_defaults_and_range() {
    let f = Fixture::new();
    let body = doc(&f, "export");
    let [mp4, webm, mkv] = commands(section(&body, "Export from the saved project"));
    let before = fs::read(f.project.join("project.json")).unwrap();
    let out = mp4.output(&f, str::to_owned);
    let progress: Vec<Value> = String::from_utf8_lossy(&out.stderr)
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect();
    assert!(
        progress
            .iter()
            .any(|event| event["stage"] == "video" && event["done"] == 60 && event["of"] == 90),
        "{progress:?}"
    );
    assert_eq!(parse_json(&passed(out))["out"], "final.mp4");
    assert_fields(
        &ffprobe(&f.path("final.mp4")),
        &json!({
            "/streams/0/codec_name":"h264", "/streams/0/width":1920, "/streams/0/height":1080,
            "/streams/0/r_frame_rate":"30/1", "/streams/0/nb_frames":"90", "/streams/1/codec_name":"aac"
        }),
    );
    assert_eq!(webm.json(&f)["out"], "review.webm");
    let webm = ffprobe(&f.path("review.webm"));
    assert_fields(
        &webm,
        &json!({"/streams/0/codec_name":"vp9", "/streams/1/codec_name":"opus"}),
    );
    let duration: f64 = webm["format"]["duration"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    assert!((1.49..=1.56).contains(&duration), "{webm}");
    assert_range_picture(&f, "review.webm");
    assert_eq!(mkv.json(&f)["out"], "archive.mkv");
    assert_fields(
        &ffprobe(&f.path("archive.mkv")),
        &json!({
            "/streams/0/codec_name":"h264", "/streams/1/codec_name":"aac"
        }),
    );
    assert_eq!(fs::read(f.project.join("project.json")).unwrap(), before);
}

#[test]
fn doc_export_background_exposes_a_job_and_log() {
    let f = Fixture::new();
    let body = doc(&f, "export");
    let [export, list, status_cmd] = commands(section(&body, "Export in the background"));
    let job = export.json(&f);
    let id = job["jobId"].as_str().unwrap();
    let output = f.path("background.mp4");
    assert_fields(
        &job,
        &json!({
            "/state":"running", "/progress":0, "/project":f.project, "/out":output
        }),
    );
    let jobs = list.json(&f);
    assert_eq!(jobs["jobs"][0]["jobId"], id);
    let until = Instant::now() + Duration::from_secs(30);
    let completed = loop {
        let output = status_cmd.output(&f, |arg| {
            if arg == "plastic-cli-123-456" {
                id.to_owned()
            } else {
                arg.to_owned()
            }
        });
        let status = parse_json(&passed(output));
        if status["state"] != "running" {
            break status;
        }
        assert!(Instant::now() < until, "export job did not complete");
        std::thread::sleep(Duration::from_millis(50));
    };
    assert_fields(
        &completed,
        &json!({
            "/jobId":id, "/state":"done", "/progress":100, "/out":output
        }),
    );
    assert_eq!(completed["logPath"], job["logPath"]);
    let log = fs::read_to_string(completed["logPath"].as_str().unwrap()).unwrap();
    assert!(
        log.lines()
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .any(|event| event["stage"] == "video" && event["done"] == 60 && event["of"] == 90),
        "{log:?}"
    );
    assert_eq!(ffprobe(&output)["streams"][0]["nb_frames"], "90");
}

#[test]
fn doc_export_rejects_overlap_only_for_the_active_project() {
    let f = Fixture::new();
    f.json(&["new", "$clip", "--out", "comparison.plastic"]);
    let body = doc(&f, "export");
    let [first, duplicate, other, cancel] = commands(section(&body, "Check an overlapping export"));
    f.write("bin/ffmpeg", "#!/bin/bash\nset -euo pipefail\ntest \"$1\" = -nostdin\ntouch \"$HOME/encoder-started\"\nexec /bin/sleep 45\n");
    fs::set_permissions(f.path("bin/ffmpeg"), fs::Permissions::from_mode(0o755)).unwrap();
    let path = std::env::join_paths(std::iter::once(f.path("bin")).chain(
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()),
    )).unwrap();
    let mut command = f.command();
    command.env("PATH", path).arg("--json").args(first.args.iter().map(|arg| f.expand(arg)));
    let job = parse_json(&passed(run(&mut command, None)));
    let id = job["jobId"].as_str().unwrap();
    struct StopJob<'a>(&'a Fixture, &'a str);
    impl Drop for StopJob<'_> {
        fn drop(&mut self) {
            let _ = self.0.output(&["jobs", "cancel", self.1], None);
        }
    }
    let _stop = StopJob(&f, id);
    let marker = f.path("home/encoder-started");
    let until = Instant::now() + Duration::from_secs(15);
    while !marker.is_file() {
        assert!(Instant::now() < until, "first export did not reach its encoder");
        std::thread::sleep(Duration::from_millis(20));
    }
    let denied = duplicate.output(&f, str::to_owned);
    assert!(!denied.status.success(), "overlapping export was accepted");
    let stderr = String::from_utf8_lossy(&denied.stderr);
    assert!(stderr.contains("export already running"), "{stderr}");
    assert_eq!(other.json(&f)["out"], "comparison.mp4");
    let result = ffprobe(&f.path("comparison.mp4"));
    assert_eq!(result["streams"][0]["nb_frames"], "90");
    assert_eq!(result["format"]["duration"], "3.000000");
    assert_eq!(f.json(&["jobs", "status", id])["state"], "running");
    let stopped = cancel.output(&f, |arg| if arg == "plastic-cli-123-456" { id } else { arg }.to_owned());
    assert_eq!(parse_json(&passed(stopped))["state"], "cancelled");
    for output in ["review.mp4", "duplicate.mp4"] {
        assert!(!f.path(output).exists());
    }
}

fn interview_fixture(f: &Fixture) {
    let mut source = f.source();
    source["project"]["media"]["interview"] = source["project"]["media"]["source"].clone();
    f.write("interview.json", &source.to_string());
    f.json(&["source", "apply", "$project", "interview.json"]);
}

#[test]
fn doc_audio_transcribes_words_and_reuses_the_bundle_cache() {
    let f = Fixture::new();
    f.speech();
    let mut timeline = f.source();
    let media = timeline["project"]["media"].as_object_mut().unwrap();
    let speech = media.remove("speech").unwrap();
    media.insert("interview".into(), speech);
    let items = timeline["project"]["tracks"][3]["items"].as_array_mut().unwrap();
    items[0]["media"] = json!("interview");
    items[0]["end"] = json!("3.5s");
    let mut repeat = items[0].clone();
    repeat["id"] = json!("repeated-interview");
    repeat["start"] = json!("6s");
    repeat["end"] = json!("6.625s");
    repeat["src_in"] = json!("0.25s");
    repeat["speed"] = json!({"rate":2});
    items.push(repeat);
    f.write("interview.json", &timeline.to_string());
    f.json(&["source", "apply", "$project", "interview.json"]);

    let body = doc(&f, "audio");
    let [source, projected, window] = commands(&body);
    let original = source.json(&f);
    assert_fields(
        &original,
        &json!({
            "/media":"interview", "/language":"en", "/cached":false, "/timeline":false,
            "/words/2/text":"brown", "/words/2/start":{"range":[0.35,0.85]},
            "/words/3/text":"fox", "/words/3/end":{"range":[0.85,1.45]},
            "/text":{"contains":"] brown\n"}
        }),
    );
    let saved = f.project.join("transcript.json");
    let transcript = fs::read(&saved).unwrap();
    assert_eq!(serde_json::from_slice::<Value>(&transcript).unwrap()[2]["media"], "interview");
    // Keep the fingerprinted model present, but make recognition fail.
    f.write("bin/whisper-cli", "#!/bin/bash\nset -euo pipefail\nexit 99\n");
    let fake = f.path("bin/whisper-cli");
    fs::set_permissions(fake, fs::Permissions::from_mode(0o755)).unwrap();
    let path = std::env::join_paths(
        std::iter::once(f.path("bin")).chain(std::env::split_paths(
            &std::env::var_os("PATH").unwrap_or_default(),
        )),
    ).unwrap();
    let cached = |example: &Example<'_>| {
        let args = example.args.iter().map(|arg| f.expand(arg));
        let mut command = f.command();
        command.env("PATH", &path).arg("--json").args(args);
        parse_json(&passed(run(&mut command, None)))
    };
    let timed = cached(&projected);
    assert_fields(
        &timed,
        &json!({
            "/cached":true, "/timeline":true,
            "/text":{"contains":"WEBVTT\n\n"}
        }),
    );
    let hits = |word: &str| timed["words"].as_array().unwrap().iter()
        .filter(|row| row["text"].as_str().unwrap().trim_end_matches('.') == word)
        .map(|row| row["start"].as_f64().unwrap()).collect::<Vec<_>>();
    let brown = original["words"][2]["start"].as_f64().unwrap();
    let starts = hits("brown");
    assert_eq!(starts.len(), 2);
    assert!((starts[0] - (2.0 + brown)).abs() < 0.002, "{starts:?}");
    assert!((starts[1] - (6.0 + (brown - 0.25) / 2.0)).abs() < 0.002, "{starts:?}");
    assert!(original["words"].as_array().unwrap().iter().any(|row|
        row["text"].as_str().unwrap().trim_end_matches('.') == "dog"
    ));
    assert!(hits("dog").is_empty());
    let filtered = cached(&window);
    assert_eq!(filtered["cached"], true);
    assert_eq!(filtered["words"], json!([]));
    assert_eq!(fs::read(saved).unwrap(), transcript);
}

fn audio_rms_db(path: &std::path::Path, from: &str, duration: &str) -> f64 {
    let out = Command::new("ffmpeg")
        .args(["-nostdin", "-hide_banner", "-ss", from, "-i"])
        .arg(path)
        .args(["-t", duration, "-af", "astats=reset=0", "-f", "null", "-"])
        .output().unwrap();
    assert!(out.status.success(), "{out:?}");
    String::from_utf8_lossy(&out.stderr).lines()
        .filter_map(|line| line.split("RMS level dB: ").nth(1))
        .next_back().unwrap().parse().unwrap()
}

#[test]
fn doc_audio_extracts_and_cleans_full_and_excerpt_soundtracks() {
    let f = Fixture::new();
    interview_fixture(&f);
    let picture = f.path("clip.mp4");
    // Quiet steady noise for the first two seconds, followed by a much louder tone.
    // The source is still a video; the command must extract its audio stream.
    let clean_input = f.path("noise-and-tone.mp4");
    passed(run(
        Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-i"]).arg(&picture)
            .args(["-f", "lavfi", "-i", "anoisesrc=color=white:amplitude=0.01:r=48000:d=3:seed=41",
                "-f", "lavfi", "-i", "aevalsrc=0.3*sin(2*PI*1000*t)*gte(t\\,2):s=48000:d=3",
                "-filter_complex", "[1:a][2:a]amix=inputs=2:normalize=0",
                "-map", "0:v:0", "-c:v", "copy", "-c:a", "aac"]).arg(&clean_input),
        None,
    ));
    fs::rename(&clean_input, &picture).unwrap();
    let before = f.source();
    let original_bytes = fs::read(&picture).unwrap();
    let body = doc(&f, "audio");
    let [full, excerpt] = commands(section(&body, "Clean or separate a source"));
    assert_fields(&full.json(&f), &json!({"/media":"interview-clean","/items_switched":0}));
    let cleaned = f.project.join("media/interview-clean.wav");
    assert_fields(
        &ffprobe(&cleaned),
        &json!({
            "/streams":{"len":1}, "/streams/0/codec_type":"audio",
            "/streams/0/sample_rate":"48000"
        }),
    );
    let original_noise = audio_rms_db(&picture, "0.5", "1");
    let cleaned_noise = audio_rms_db(&cleaned, "0.5", "1");
    let cleaned_tone = audio_rms_db(&cleaned, "2.2", "0.4");
    assert!(cleaned_noise < original_noise - 6.0, "{cleaned_noise} vs {original_noise}");
    assert!((-22.0..-7.0).contains(&cleaned_tone), "{cleaned_tone}");

    assert_fields(&excerpt.json(&f), &json!({"/media":"excerpt-clean","/items_switched":0}));
    let ranged = f.project.join("media/excerpt-clean.wav");
    let stream = &ffprobe(&ranged)["streams"][0];
    assert_eq!(stream["duration_ts"], 72_000);
    assert!(audio_rms_db(&ranged, "0.2", "0.6") < -55.0);
    assert!((-22.0..-7.0).contains(&audio_rms_db(&ranged, "1.15", "0.25")));
    let after = f.source();
    assert_fields(&after, &json!({"/project/media/excerpt-clean/duration":{"seconds":1.5}}));
    assert_eq!(after["project"]["tracks"], before["project"]["tracks"]);
    assert_eq!(fs::read(picture).unwrap(), original_bytes);
}

#[test]
fn doc_audio_rejects_video_without_an_audio_stream() {
    let f = Fixture::new();
    interview_fixture(&f);
    let silent = f.path("silent.mp4");
    passed(run(Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-i"]).arg(f.path("clip.mp4"))
        .args(["-an", "-c:v", "copy"]).arg(&silent), None));
    fs::rename(silent, f.path("clip.mp4")).unwrap();
    let body = doc(&f, "audio");
    let [clean, excerpt] = commands(section(&body, "Clean or separate a source"));
    let before = f.source();
    for cmd in [clean, excerpt] {
        let out = cmd.output(&f, str::to_owned);
        assert_eq!(out.status.code(), Some(1), "{out:?}");
        assert!(String::from_utf8_lossy(&out.stderr).contains("matches no streams"), "{out:?}");
        assert!(!f.project.join("media/interview-clean.wav").exists());
        assert!(!f.project.join("media/excerpt-clean.wav").exists());
        assert_eq!(f.source(), before);
    }
}

#[test]
fn doc_audio_inspects_silence_waveform_levels_and_loudness() {
    let f = Fixture::new();
    interview_fixture(&f);
    let body = doc(&f, "audio");
    let [silence, waveform, levels, loudness] = commands(section(&body, "Inspect one source"));
    let before = f.source();
    assert_fields(
        &silence.json(&f),
        &json!({
            "/threshold_db":-38, "/min_seconds":{"range":[0.349,0.351]},
            "/silences":{"len":2}, "/silences/1/from":{"range":[0.98,1.07]},
            "/silences/1/to":{"range":[1.85,1.94]}
        }),
    );
    assert_eq!(waveform.json(&f)["width"], 900);
    let (w, h, rgba) = png_pixels(&fs::read(f.path("waveform.png")).unwrap());
    assert_eq!((w, h), (900, 200));
    let ink = |x: usize| {
        rgba.as_chunks::<{ 900 * 4 }>().0.iter()
            .filter(|row| row[x * 4..][..4] == [120, 200, 255, 255])
            .count()
    };
    assert_eq!(ink(450), 1, "middle window has no signal");
    assert!((50..=81).contains(&ink(765)), "tail must contain the tone");
    assert_fields(
        &levels.json(&f),
        &json!({
            "/peak":{"len":9}, "/rms":{"len":9}, "/dbfs":{"len":9},
            "/peak/4":{"range":[0,0.001]}, "/rms/4":{"range":[0,0.001]}, "/dbfs/4":{"range":[-96,-70]},
            "/peak/8":{"range":[0.29,0.46]}, "/rms/8":{"range":[0.22,0.28]}, "/dbfs/8":{"range":[-14,-8]}
        }),
    );
    assert_fields(
        &loudness.json(&f),
        &json!({
            "/integrated_lufs":{"range":[-18,-7]}, "/true_peak_dbtp":{"range":[-12,-5]},
            "/range_lu":{"range":[17,23]}, "/mean_volume_db":{"range":[-17,-13]},
            "/max_volume_db":{"range":[-12,-5]}
        }),
    );
    assert_eq!(f.source(), before);
}

#[test]
fn doc_audio_accepts_a_standalone_file_and_rejects_a_source_without_audio() {
    let f = Fixture::new();
    fs::copy(f.path("clip.mp4"), f.path("recording.mp4")).unwrap();
    let body = doc(&f, "audio");
    let guide = section(&body, "Inspect one source");
    let (_, second_block) = guide.split_once("\n```\n").unwrap();
    let [silence, loudness] = commands(second_block);
    let before = f.source();
    assert_fields(
        &silence.json(&f),
        &json!({
            "/file":"recording.mp4", "/silences":{"len":2}, "/silences/0/from":0
        }),
    );
    assert_fields(
        &loudness.json(&f),
        &json!({
            "/integrated_lufs":{"range":[-18,-7]}, "/max_volume_db":{"range":[-12,-5]}
        }),
    );
    for cmd in [silence, loudness] {
        let out = cmd.output(&f, |word| {
            if word == "recording.mp4" {
                "still.png".into()
            } else {
                word.to_owned()
            }
        });
        assert_eq!(out.status.code(), Some(1), "{out:?}");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("matches no streams"),
            "{out:?}"
        );
    }
    assert_eq!(f.source(), before);
}

#[test]
fn doc_audio_searches_saved_words_then_builds_timed_captions() {
    let f = Fixture::new();
    f.transcript();
    let transcript = f.project.join("transcript.json");
    let words = fs::read_to_string(&transcript)
        .unwrap()
        .replace("Parity", "Release")
        .replace("proof", "date");
    fs::write(&transcript, words.as_bytes()).unwrap();
    let before = f.source();
    let body = doc(&f, "audio");
    let [search, preview, apply] = commands(section(&body, "Search and caption saved words"));
    assert_fields(
        &search.json(&f),
        &json!({
            "/source/0/media":"source", "/source/0/text":"Release date", "/source/0/start":0.5,
            "/source/0/end":1, "/timeline/0/text":"Release date", "/timeline/0/start":0.5
        }),
    );
    assert_fields(
        &preview.json(&f),
        &json!({
            "/applied":false, "/caption_lines":2, "/source":{"contains":"captionText=\"Release date\""}
        }),
    );
    assert_eq!(f.source(), before);
    assert_fields(
        &apply.json(&f),
        &json!({"/applied":true,"/caption_lines":2,"/preset":"word-pop"}),
    );
    assert_fields(
        &f.source(),
        &json!({
            "/project/tracks/2/items/0/text":"Release date",
            "/project/tracks/2/items/0/words/0/text":"Release",
            "/project/tracks/2/items/0/start":{"seconds":0.5},
            "/project/tracks/2/items/0/words/0/start":{"seconds":0},
            "/project/tracks/2/items/0/words/0/end":{"seconds":0.25},
            "/project/tracks/2/items/0/words/1/text":"date",
            "/project/tracks/2/items/0/words/1/start":{"seconds":0.25},
            "/project/tracks/2/items/0/words/1/end":{"seconds":0.5}
        }),
    );
    let tsx = f.tsx();
    assert!(
        tsx.contains("captionWordTimings") && tsx.contains("captionText=\"Release date\""),
        "{tsx}"
    );
    assert_eq!(fs::read(&transcript).unwrap(), words.as_bytes());
}

#[test]
fn doc_audio_keeps_cached_words_and_recognizes_the_new_source() {
    let f = Fixture::new();
    f.speech();
    fs::copy(f.path("speech.wav"), f.path("muted.wav")).unwrap();
    let track = r#"<track id="muted" kind="audio" muted>
        <audio id="muted-clip" src="./muted.wav" start={6} end={9} />
    </track></timeline>"#;
    let tsx = f.tsx();
    f.write("with-muted.tsx", &tsx.replacen("</timeline>", track, 1));
    assert_eq!(f.json(&["source", "apply", "$project", "with-muted.tsx"])["applied"], true);
    f.write("library/demo.plastic/transcript.json", r#"[
      {"text":"Release","start":0.5,"end":0.75,"media":"source","src":[0.5,0.75]},
      {"text":"date","start":0.75,"end":1.0,"media":"source","src":[0.75,1.0]}
    ]"#);
    // The command must use the saved words without decoding the offline original.
    fs::rename(f.path("clip.mp4"), f.path("offline.mp4")).unwrap();
    let transcript = f.project.join("transcript.json");
    let words = fs::read_to_string(&transcript).unwrap();
    let source = f.source();
    let history = f.json(&["history", "$project"]);
    let body = doc(&f, "audio");
    let [preview, apply, search] = commands(section(&body, "Fill in an audible source"));
    let draft = preview.json(&f);
    assert_eq!(draft["applied"], false);
    for phrase in ["Release date", "brown fox"] {
        assert!(draft["source"].as_str().unwrap().contains(&format!("captionText=\"{phrase}\"")), "{draft}");
    }
    assert_eq!(f.source(), source);
    assert_eq!(f.json(&["history", "$project"]), history);
    assert_eq!(fs::read_to_string(&transcript).unwrap(), words);
    let result = apply.json(&f);
    assert_eq!(result["applied"], true);
    assert_eq!(result["caption_lines"], draft["caption_lines"]);
    let saved = parse_json(&fs::read_to_string(transcript).unwrap());
    let old = parse_json(&words);
    assert_eq!(&saved.as_array().unwrap()[..2], old.as_array().unwrap());
    assert!(saved.as_array().unwrap()[2..].iter().all(|word| word["media"] == "speech"), "{saved}");
    let found = search.json(&f);
    assert_fields(&found, &json!({
        "/source":{"len":1},"/source/0/media":"speech","/source/0/text":"brown fox",
        "/source/0/start":{"range":[0.35,0.85]},
        "/timeline":{"len":1},"/timeline/0/start":{"range":[2.35,2.85]}
    }));
    let tsx = f.tsx();
    for phrase in ["Release date", "brown fox"] {
        assert!(tsx.contains(&format!("captionText=\"{phrase}\"")), "{tsx}");
    }
}

#[test]
fn doc_synced_captions_transcribes_applies_and_renders_the_saved_words() {
    let f = Fixture::new();
    f.speech();
    let mut edit = f.source();
    edit["project"]["tracks"][1]["muted"] = json!(true);
    let tracks = edit["project"]["tracks"].as_array_mut().unwrap();
    let captions = tracks.iter().position(|t| t["kind"] == "caption").unwrap();
    let caption_track = tracks.remove(captions);
    tracks.insert(0, caption_track);
    f.write("speech-only.json", &edit.to_string());
    f.json(&["source", "apply", "$project", "speech-only.json"]);
    let body = doc(&f, "synced-captions");
    let [mix, source] = commands(section(&body, "Recognize speech"));
    let [preview, apply] = commands(section(&body, "Preview and apply captions"));
    let [verify, look] = commands(section(&body, "Check the saved captions"));
    assert_eq!(mix.json(&f)["language"], "en");
    let heard = parse_json(&passed(source.output(&f, |arg| {
        if arg == "interview" { "speech" } else { arg }.to_owned()
    })));
    assert_eq!(heard["media"], "speech");
    assert_eq!(heard["words"][2]["text"], "brown");
    let before = f.source();
    let words = fs::read(f.project.join("transcript.json")).unwrap();
    let planned = preview.json(&f);
    assert_eq!(planned["applied"], false);
    // Whisper may or may not capitalise the first word; the documented flow is about the planned captions.
    assert!(planned["source"].as_str().unwrap().to_lowercase().contains("captiontext=\"the quick brown fox\""), "{planned}");
    assert_eq!(f.source(), before);
    assert_eq!(fs::read(f.project.join("transcript.json")).unwrap(), words);
    let base = f.json(&["look", "$project", "--at", "2.5,3.5,4.5", "--out", "before-captions"]);
    assert_eq!(apply.json(&f)["applied"], true);
    let after = f.tsx();
    assert!(after.contains("captionPresetId=\"word-pop-v2\""), "{after}");
    assert!(after.contains("captionWordTimings"), "{after}");
    assert_eq!(verify.json(&f)["ok"], true);
    let rendered = look.json(&f);
    assert_eq!(rendered["sheet"], "captions.jpg");
    assert_eq!(ffprobe(&f.path("captions.jpg"))["streams"][0]["codec_name"], "mjpeg");
    let (_, _, before_pixels) = frame_pixels(&f, &base, 0);
    let (_, _, after_pixels) = frame_pixels(&f, &rendered, 0);
    let changed = after_pixels.as_chunks::<4>().0.iter().zip(before_pixels.as_chunks::<4>().0.iter())
        .filter(|(after, before)| after != before).count();
    assert!(changed >= 10, "expected visible caption pixels, got {changed}");
}

fn frame_pixels(f: &Fixture, report: &Value, index: usize) -> (u32, u32, Vec<u8>) {
    let frame = report["frames"][index]["frame"].as_str().unwrap();
    png_pixels(&fs::read(f.path(frame)).unwrap())
}

#[test]
fn doc_motion_graphic_carries_its_anchor_over_footage() {
    let f = Fixture::new();
    let mut source = f.source();
    source["project"]["tracks"][0]["items"] = json!([]);
    f.write("footage-only.json", &source.to_string());
    f.json(&["source", "apply", "$project", "footage-only.json"]);
    let body = doc(&f, "motion-graphics");
    f.write("anchor.tsx", &super::code_example(&body, "anchor.tsx").unwrap());
    let [check, place, look] = commands(section(&body, "Place and inspect the graphic"));
    let base = f.json(&[
        "look", "$project", "--range", "0.5,1.5", "--every", "0.25", "--out", "without-anchor",
    ]);
    let checked = check.json(&f);
    assert_eq!(checked["sheet"], "anchor.png");
    assert_eq!(checked["frames"].as_array().unwrap().len(), 6);
    assert_eq!(ffprobe(&f.path("anchor.png"))["streams"][0]["codec_name"], "png");
    place.json(&f);
    let bundle = f.source();
    let item = &bundle["project"]["tracks"][0]["items"][0];
    assert_fields(item, &json!({
        "/type":"code", "/media":"gfx-anchor", "/start":{"seconds":0}, "/end":{"seconds":3}
    }));
    let rendered = look.json(&f);
    assert_eq!(rendered["sheet"], "anchor-edit.png");
    assert_eq!(ffprobe(&f.path("anchor-edit.png"))["streams"][0]["codec_name"], "png");
    assert_eq!(rendered["frames"].as_array().unwrap().len(), 5);
    let mut left_edges = Vec::new();
    for (i, at) in [0.5, 0.75, 1.0, 1.25, 1.5].into_iter().enumerate() {
        assert_eq!(rendered["frames"][i]["at"], at);
        let (w, h, rgba) = frame_pixels(&f, &rendered, i);
        assert_eq!((w, h), (160, 90));
        let (_, _, original) = frame_pixels(&f, &base, i);
        let composited = rgba.as_chunks::<4>().0;
        let footage = original.as_chunks::<4>().0;
        let left = (46..90)
            .find(|&x| {
                let p = 44 * 160 + x;
                composited[p] == [141, 226, 192, 255] && composited[p] != footage[p]
            })
            .unwrap_or_else(|| panic!("anchor missing at {at}s"));
        left_edges.push(left);

        let mut title_pixels = 0;
        for (p, (above, below)) in composited.iter().zip(footage).enumerate() {
            if above == below {
                continue;
            }
            let (x, y) = (p % 160, p / 160);
            if (left - 1..left + 4).contains(&x) && (42..47).contains(&y) {
                continue;
            }
            assert!(
                (left + 5..120).contains(&x) && (39..54).contains(&y),
                "footage covered outside the dot and title at ({x}, {y}) at {at}s"
            );
            title_pixels += 1;
        }
        if i == 0 {
            assert_eq!(title_pixels, 0, "title must start hidden");
        }
        if i >= 2 {
            assert!(title_pixels > 10, "title not visible at {at}s");
        }
    }
    assert!((83..=85).contains(&left_edges[0]), "{left_edges:?}");
    assert!((48..=50).contains(&left_edges[4]), "{left_edges:?}");
    assert!(left_edges.windows(2).all(|pair| pair[0] > pair[1]), "{left_edges:?}");
}

#[test]
fn doc_code_checks_places_and_composites_an_animated_graphic() {
    let f = Fixture::new();
    let body = doc(&f, "code");
    let guide = section(&body, "Check and place a graphic");
    let [check, place, look] = commands(guide);
    f.write("tag.tsx", &super::code_example(guide, "tag.tsx").unwrap());
    let base = f.json(&["look", "$project", "--at", "0.25,0.5,1.5", "--out", "without-tag"]);
    let result = check.json(&f);
    assert_eq!(result["findings"], json!([]), "{result}");
    assert_eq!(result["frames"][0]["painted"], false, "{result}");
    assert_eq!(result["frames"][5]["painted"], true, "{result}");
    assert_eq!(ffprobe(&f.path("tag.png"))["streams"][0]["codec_name"], "png");
    place.json(&f);
    let source = f.source();
    let track = &source["project"]["tracks"][0];
    assert_eq!(track["name"], "Graphics");
    assert_fields(&track["items"][0], &json!({
        "/type":"code", "/media":"gfx-tag", "/start":{"seconds":0.5}, "/end":{"seconds":2.5}
    }));
    let review = look.json(&f);
    for i in [0, 1] {
        assert_eq!(frame_pixels(&f, &review, i), frame_pixels(&f, &base, i));
    }
    let (w, h, pixels) = frame_pixels(&f, &review, 2);
    let (_, _, original) = frame_pixels(&f, &base, 2);
    let changed: Vec<_> = pixels.as_chunks::<4>().0.iter().zip(original.as_chunks::<4>().0.iter())
        .enumerate().filter(|(_, (after, before))| after != before).map(|(i, _)| i).collect();
    assert_eq!((w, h), (160, 90));
    assert!(changed.len() > 20, "{changed:?}");
    assert!(changed.into_iter().all(|i| i % 160 < 80 && i / 160 > 45));
}

#[test]
fn doc_code_uses_a_saved_media_binding_in_the_composite() {
    let f = Fixture::new();
    let body = doc(&f, "code");
    let guide = section(&body, "Bind an image or video");
    let [add, check, place, look] = commands(guide);
    f.write("badge.tsx", &super::code_example(guide, "badge.tsx").unwrap());
    fs::copy(f.path("still.png"), f.path("badge.png")).unwrap();
    assert_eq!(add.json(&f)["media"], "badge");
    let report = check.json(&f);
    assert_eq!(report["findings"], json!([]), "{report}");
    assert_eq!(report["frames"][2]["painted"], true, "{report}");
    place.json(&f);
    let source = f.source();
    assert_eq!(source["project"]["media"]["gfx-badge"]["assets"]["badge"], "badge");
    let base = f.json(&["look", "$project", "--at", "0", "--out", "without-badge"]);
    let review = look.json(&f);
    let (w, _, pixels) = frame_pixels(&f, &review, 0);
    let w = w as usize;
    let pixel = |x: usize, y: usize| &pixels[(y * w + x) * 4..][..4];
    assert_eq!(pixel(12, 12), [210, 210, 210, 255]);
    assert_ne!(pixel(145, 75), pixel(12, 12));
    let (_, _, without_badge) = frame_pixels(&f, &base, 0);
    assert_ne!(&without_badge[(12 * w + 12) * 4..][..4], [210, 210, 210, 255]);
}

#[test]
fn doc_code_samples_a_video_binding_with_offset_loop_and_hold() {
    let f = Fixture::new();
    let body = doc(&f, "code");
    let guide = section(&body, "Start partway into a video binding");
    let [add, check_loop, check_hold, place, look] = commands(guide);
    f.write("inset.tsx", &super::code_example(guide, "inset.tsx").unwrap());
    passed(run(Command::new("ffmpeg").args([
        "-nostdin", "-v", "error", "-f", "lavfi", "-i", "color=red:s=160x90:r=24:d=1",
        "-f", "lavfi", "-i", "color=blue:s=160x90:r=24:d=1",
        "-filter_complex", "[0:v][1:v]concat=n=2:v=1:a=0",
        "-c:v", "libx264", "-threads", "1",
    ]).arg(f.path("detail.mp4")), None));
    assert_eq!(add.json(&f)["media"], "detail");
    let before = f.json(&["look", "$project", "--at", "0.5,1.5", "--width", "160", "--out", "before-inset"]);
    let sample = |report: &Value, i: usize, color: usize| {
        let (w, h, pixels) = frame_pixels(&f, report, i);
        assert_eq!((w, h), (160, 90));
        let start = (10 * 160 + 10) * 4;
        let pixel = &pixels[start..start + 4];
        assert!(
            pixel[color] >= 240 && pixel[2 - color] <= 35 && pixel[1] <= 35 && pixel[3] == 255,
            "frame {i}: expected channel {color}, got {pixel:?}"
        );
        pixels
    };
    let looped = check_loop.json(&f);
    sample(&looped, 0, 2);
    sample(&looped, 5, 0);
    let held = check_hold.json(&f);
    sample(&held, 0, 2);
    sample(&held, 5, 2);
    place.json(&f);
    let review = look.json(&f);
    for (i, color) in [2, 0].into_iter().enumerate() {
        let with = sample(&review, i, color);
        let (_, _, without) = frame_pixels(&f, &before, i);
        let outside = (80 * 160 + 100) * 4;
        assert_eq!(&with[outside..outside + 4], &without[outside..outside + 4]);
    }
}

#[test]
fn doc_code_stamps_distinct_graphics_from_data() {
    let f = Fixture::new();
    let body = doc(&f, "code");
    for file in ["cue.jsx", "cues.tsx"] {
        f.write(file, &super::code_example(&body, file).unwrap());
    }
    let data = body.split_once("```json cues.json\n").unwrap().1;
    f.write("cues.json", data.split_once("\n```").unwrap().0);
    let [create, check, apply, look] = commands(section(&body, "Make graphics from a data list"));
    create.json(&f);
    let path = f.path("cues.plastic/project.json");
    let assert_cues = |ids: &[&str], colors: [[u8; 4]; 2]| {
        let before = fs::read(&path).unwrap();
        assert_eq!(check.json(&f)["ok"], true);
        assert_eq!(fs::read(&path).unwrap(), before);
        assert_eq!(apply.json(&f)["applied"], true);
        let saved: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let cues = saved["project"]["tracks"][0]["items"].as_array().unwrap();
        let actual: Vec<_> = cues.iter().map(|cue| cue["id"].as_str().unwrap()).collect();
        assert_eq!(actual, ids, "saved cues must come from cues.json");

        let result = look.json(&f);
        assert_eq!(result["frames"].as_array().unwrap().len(), 2);
        for (index, (at, color)) in [0.5, 1.5].into_iter().zip(colors).enumerate() {
            assert_eq!(result["frames"][index]["at"], at);
            let (w, h, rgba) = frame_pixels(&f, &result, index);
            assert_eq!((w, h), (160, 90));
            let center = (45 * 160 + 80) * 4;
            assert_eq!(rgba[center..center + 4], color);
        }
    };
    assert_cues(&["warm", "cool"], [[255, 32, 0, 255], [0, 200, 255, 255]]);

    f.write(
        "cues.json",
        r##"[{"id":"green","start":0,"end":2,"color":"#20ff00"}]"##,
    );
    assert_cues(&["green"], [[32, 255, 0, 255]; 2]);
}

#[test]
fn doc_code_rejects_a_wall_clock_before_drawing() {
    let f = Fixture::new();
    let body = doc(&f, "code");
    let guide = section(&body, "Check that a graphic uses only frame inputs");
    let [check] = commands(guide);
    f.write("clock.tsx", &super::code_example(guide, "clock.tsx").unwrap());
    let out = check.output(&f, str::to_owned);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let report = parse_json(&String::from_utf8(out.stdout).unwrap());
    assert_eq!(report["ok"], false, "{report}");
    assert!(report["findings"].to_string().contains("Date"), "{report}");
}

#[test]
fn doc_shader_checks_then_renders_the_file_backed_placement() {
    let f = Fixture::new();
    let body = doc(&f, "shader");
    assert_file_backed_shader(&f, &body);
}

fn assert_file_backed_shader(f: &Fixture, body: &str) {
    let guide = section(body, "Check and render a file-backed shader");
    let [check, apply, look] = commands(guide);
    let block = |language: &str| {
        guide.split_once(&format!("```{language}\n")).unwrap().1
            .split_once("\n```").unwrap().0
    };
    let glsl = block("text review.glsl");
    let shader_file = "shaders/review.glsl";
    let edits = f.tsx();
    let (before_track, tracks) = edits.split_once("\n    <track ").unwrap();
    f.write("timeline.tsx", &format!(
        "{before_track}\n    {}\n    <track {tracks}", block("jsx timeline.tsx")
    ));
    let base = f.json(&["look", "$project", "--at", "0.5,1.5,2.5", "--out", "ungraded"]);
    let saved = f.source();
    f.write(shader_file, "void missingMain() {}");
    let invalid = check.output(f, str::to_owned);
    assert_eq!(invalid.status.code(), Some(1), "{invalid:?}");
    let report = parse_json(&String::from_utf8(invalid.stdout).unwrap());
    assert!(report["shaders"].to_string().contains("review-tint"), "{report}");
    assert_eq!(f.source(), saved);
    f.write(shader_file, glsl);
    let preflight = check.json(f);
    assert_eq!(preflight["ok"], true);
    assert!(preflight["ops"].to_string().contains("review-tint"));
    assert_eq!(f.source(), saved);
    assert_eq!(apply.json(f)["applied"], true);
    let review = look.json(f);
    for i in [0, 2] {
        assert_eq!(frame_pixels(f, &review, i), frame_pixels(f, &base, i));
    }
    let (w, h, pixels) = frame_pixels(f, &review, 1);
    let center = ((h / 2 * w + w / 2) * 4) as usize;
    assert!(pixels[center] == 0 && (126..=129).contains(&pixels[center + 1])
        && pixels[center + 2..center + 4] == [0, 255], "{:?}", &pixels[center..center + 4]);
    assert_ne!(frame_pixels(f, &review, 1), frame_pixels(f, &base, 1));
}

#[test]
fn doc_verify_reports_zero_length_overlaps_and_gaps_without_saving() {
    let f = Fixture::new();
    let body = doc(&f, "verify");
    let [verify] = commands(section(&body, "Read the findings"));
    assert_eq!(verify.json(&f)["ok"], true);
    let saved = f.project.join("project.json");
    let mut document = parse_json(&fs::read_to_string(&saved).unwrap());
    let items = document["project"]["tracks"][1]["items"].as_array_mut().unwrap();
    let new = |id, from, to| {
        let mut item = items[0].clone();
        item["id"] = json!(id);
        item["start"] = json!(from);
        item["end"] = json!(to);
        item
    };
    *items = vec![
        new("first", "0s", "0.75s"),
        new("overlap", "0.5s", "1s"),
        new("later", "2s", "6s"),
    ];
    let bytes = serde_json::to_vec_pretty(&document).unwrap();
    fs::write(&saved, &bytes).unwrap();
    let out = verify.output(&f, str::to_owned);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let report = parse_json(&String::from_utf8(out.stdout).unwrap());
    assert_eq!(report["ok"], false);
    let findings = report["findings"].as_array().unwrap();
    for (id, level, message) in [
        (Some("later"), "error", "past its 3.000s end"),
        (Some("overlap"), "warning", "overlaps first by 0.250s"),
        // The upper title covers through 1.250s; the next 24 fps frame is black.
        (None, "warning", "black from 1.292s to 2.000s"),
    ] {
        assert!(findings.iter().any(|row|
            row["item"] == json!(id) && row["severity"] == level
                && row["message"].as_str().unwrap().contains(message)
                && !row["fix"].as_str().unwrap().is_empty()
        ), "missing {message}: {report}");
    }
    assert_eq!(fs::read(saved).unwrap(), bytes);
    document["project"]["tracks"][1]["items"][2]["end"] = json!("2s");
    let zero_bytes = serde_json::to_vec_pretty(&document).unwrap();
    let saved = f.project.join("project.json");
    fs::write(&saved, &zero_bytes).unwrap();
    let out = verify.output(&f, str::to_owned);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(String::from_utf8_lossy(&out.stderr).contains("item later: bad span"), "{out:?}");
    assert_eq!(fs::read(saved).unwrap(), zero_bytes);
}

struct Web {
    url: String,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl Web {
    fn new() -> Self {
        Self::with_files(None)
    }

    fn with_media(media: Option<Vec<u8>>) -> Self {
        Self::with_files(media.map(|bytes| BTreeMap::from([
            ("/clip.mp4?take=1&version=2".to_owned(), ("video/mp4", bytes)),
        ])))
    }

    fn with_files(files: Option<BTreeMap<String, (&'static str, Vec<u8>)>>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        let worker = thread::spawn(move || {
            while !flag.load(Ordering::Relaxed) {
                let Ok((mut stream, _)) = listener.accept() else {
                    thread::sleep(Duration::from_millis(5));
                    continue;
                };
                stream.set_nonblocking(false).unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(1)))
                    .unwrap();
                stream
                    .set_write_timeout(Some(Duration::from_secs(1)))
                    .unwrap();
                let Some((request, has_cookie)) = support::read_http_headers(&stream) else {
                    continue;
                };
                if let Some(files) = &files {
                    let path = request.split_whitespace().nth(1).unwrap_or("");
                    let (status, mime, bytes): (_, _, &[u8]) = match files.get(path) {
                        Some((mime, bytes)) => ("200 OK", *mime, bytes),
                        None => ("404 Not Found", "text/plain", b"unexpected fixture URL"),
                    };
                    if write!(stream,
                        "HTTP/1.1 {status}\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        bytes.len()).is_ok()
                    {
                        let _ = stream.write_all(bytes);
                    }
                    continue;
                }
                let (status, body) = match request.split_whitespace().nth(1) {
                    Some("/unavailable") if has_cookie => (
                        "404 Not Found",
                        "<title>Cookie leaked</title><body style='background:#f0f'>",
                    ),
                    Some("/unavailable") => (
                        "404 Not Found",
                        "<title>Fixture error</title><body style='background:#0ff'>",
                    ),
                    Some("/other") => (
                        "200 OK",
                        "<title>Second page</title><body style='background:#f0f'>",
                    ),
                    Some("/") => (
                        "200 OK",
                        r#"<!doctype html><title>First page</title>
<style>
body { margin: 0; height: 480px; background: #f00; }
h1 { position: absolute; margin: 0; left: 20px; width: 40px; height: 30px; }
h1:first-of-type { top: 20px; background: #008000; }
h1:last-of-type { top: 60px; background: #fff; }
#motion { position: absolute; top: 100px; width: 16px; height: 16px; background: #000; }
#late { position: absolute; top: 410px; width: 16px; height: 16px; background: #000; }
@media (prefers-reduced-motion: reduce) { #motion { background: #fff; } }
@media (prefers-color-scheme: dark) { body { background: #00f; } }
</style>
<h1 aria-label="First"></h1><h1 aria-label="Second"></h1>
<div id="motion"></div><div id="late"></div>
<script>setTimeout(() => document.querySelector('#late').style.background = '#ff0', 1800)</script>"#,
                    ),
                    _ => ("404 Not Found", "<title>Unexpected fixture URL</title>"),
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Type: text/html\r\nSet-Cookie: prior=1; Path=/\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        Self {
            url,
            stop,
            worker: Some(worker),
        }
    }

    fn run(&self, f: &Fixture, example: &Example<'_>) -> Value {
        let out = example.output(f, |arg| match arg {
            "https://example.com" => self.url.clone(),
            "https://example.org" => format!("{}/other", self.url),
            "https://example.com/unavailable" => format!("{}/unavailable", self.url),
            word => word.to_owned(),
        });
        parse_json(&passed(out))
    }
}

#[test]
fn cli_download_and_media_add_select_a_real_stream_at_the_height_cap() {
    let f = Fixture::new();
    let mut files = BTreeMap::new();
    let playlist = "application/vnd.apple.mpegurl";
    // The first manifest catches codec-first selection at a lower resolution; the second checks
    // the H.264 tie-break at equal resolution. Both provide AAC as a separate HLS stream.
    let mut master = String::from("#EXTM3U\n");
    let mut codec_master = String::from("#EXTM3U\n");
    for (label, width, height, bitrate, encoder, codec, options) in [
        (
            "small",
            80,
            46,
            180_000,
            "libx264",
            "avc1.64001e",
            &[] as &[&str],
        ),
        (
            "large-hevc",
            160,
            90,
            650_000,
            "libx265",
            "hvc1.1.6.L30.B0",
            &["-x265-params", "pools=1:frame-threads=1:log-level=error"] as &[&str],
        ),
        (
            "large-h264",
            160,
            90,
            700_000,
            "libx264",
            "avc1.64001e",
            &[] as &[&str],
        ),
    ] {
        let out = format!("{label}.ts");
        passed(run(Command::new("ffmpeg").current_dir(&f.dir.0)
            .args(["-nostdin", "-v", "error", "-i", "clip.mp4", "-t", "1", "-vf"])
            .arg(format!("scale={width}:{height}"))
            .args(["-an", "-c:v", encoder, "-threads", "1"]).args(options)
            .args(["-f", "mpegts", &out]), None));
        files.insert(format!("/{out}"), ("video/mp2t", fs::read(f.path(&out)).unwrap()));
        let media = format!("#EXTM3U\n#EXT-X-TARGETDURATION:2\n#EXT-X-MEDIA-SEQUENCE:0\n#EXTINF:1.0,\n{out}\n#EXT-X-ENDLIST\n");
        files.insert(format!("/{label}.m3u8"), (playlist, media.into_bytes()));
        let row = format!(
            "#EXT-X-STREAM-INF:BANDWIDTH={bitrate},RESOLUTION={width}x{height},CODECS=\"{codec}\"\n{label}.m3u8\n"
        );
        if label != "large-h264" {
            master.push_str(&row);
        }
        if label != "small" {
            codec_master.push_str(&row);
        }
    }

    passed(run(Command::new("ffmpeg").current_dir(&f.dir.0)
        .args(["-nostdin", "-v", "error", "-i", "clip.mp4", "-t", "1", "-vn", "-c:a", "aac", "-threads", "1", "-f", "mpegts", "audio.ts"]), None));
    files.insert("/audio.ts".to_owned(), ("video/mp2t", fs::read(f.path("audio.ts")).unwrap()));
    files.insert("/audio.m3u8".to_owned(), (playlist, b"#EXTM3U\n#EXT-X-TARGETDURATION:2\n#EXT-X-MEDIA-SEQUENCE:0\n#EXTINF:1.0,\naudio.ts\n#EXT-X-ENDLIST\n".to_vec()));
    let audio_stream = "#EXT-X-STREAM-INF:BANDWIDTH=128000,CODECS=\"mp4a.40.2\"\naudio.m3u8\n";
    master.insert_str("#EXTM3U\n".len(), audio_stream);
    codec_master.insert_str("#EXTM3U\n".len(), audio_stream);
    files.insert("/master.m3u8".to_owned(), (playlist, master.into_bytes()));
    files.insert("/codec-master.m3u8".to_owned(), (playlist, codec_master.into_bytes()));
    let web = Web::with_files(Some(files));
    let url = format!("{}/master.m3u8", web.url);
    for (cap, height, codec) in [("50", 46, "h264"), ("90", 90, "hevc"), ("1", 90, "hevc")] {
        let out = format!("height-{cap}.mp4");
        assert_eq!(f.json(&["download", &url, "--max-height", cap, "--out", &out])["files"], json!([out]));
        let probe = ffprobe(&f.path(&out));
        let streams = probe["streams"].as_array().unwrap();
        let video = streams.iter().find(|stream| stream["codec_type"] == "video").unwrap();
        let audio = streams.iter().find(|stream| stream["codec_type"] == "audio").unwrap();
        assert_eq!(video["height"], height);
        assert_eq!(video["codec_name"], codec);
        assert_eq!(audio["codec_name"], "aac");
    }
    let codec_tie = f.path("codec-tie.mp4");
    let codec_url = format!("{}/codec-master.m3u8", web.url);
    f.json(&["download", &codec_url, "--max-height", "90", "--out", codec_tie.to_str().unwrap()]);
    let probe = ffprobe(&codec_tie);
    let streams = probe["streams"].as_array().unwrap();
    let video = streams.iter().find(|stream| stream["codec_type"] == "video").unwrap();
    let audio = streams.iter().find(|stream| stream["codec_type"] == "audio").unwrap();
    assert_eq!(video["height"], 90);
    assert_eq!(video["codec_name"], "h264");
    assert_eq!(audio["codec_name"], "aac");
    let added = f.json(&["media", "add", "$project", &url, "--max-height", "50", "--id", "bounded"]);
    assert_eq!(added["media"], "bounded");
    let probed = f.json(&["media", "probe", "$project", "bounded"]);
    assert_eq!(probed["video"]["height"], 46);
    assert_eq!(probed["video"]["codec"], "h264");
    assert_eq!(probed["audio"]["codec"], "aac");
    assert!(probed["path"].as_str().unwrap().starts_with(f.project.join("media").to_str().unwrap()));

    let call = json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{
        "name":"download_media","arguments":{"project":f.project,"url":url,"maxHeight":50}
    }});
    let reply = parse_json(&passed(f.output(&["mcp"], Some(&format!("{call}\n")))));
    assert_eq!(reply["result"]["isError"], false, "{reply}");
    let result = parse_json(reply["result"]["content"][0]["text"].as_str().unwrap());
    let id = result["media"].as_str().unwrap();
    let imported = f.json(&["media", "probe", "$project", id]);
    assert_eq!(imported["video"]["height"], 46);
    assert_eq!(imported["video"]["codec"], "h264");
    assert_eq!(imported["audio"]["codec"], "aac");
    assert_eq!(f.source()["project"]["tracks"][1]["items"].as_array().unwrap().len(), 1);
}

impl Drop for Web {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.worker.take().unwrap().join().unwrap();
    }
}

fn capture_pixel(f: &Fixture, result: &Value, at: (usize, usize)) -> [u8; 3] {
    let path = f.path(result["path"].as_str().unwrap());
    let (w, h, pixels) = png_pixels(&fs::read(path).unwrap());
    assert_eq!(result["width"], w);
    assert_eq!(result["height"], h);
    let stride = pixels.len() / (w * h) as usize;
    let offset = (at.1 * w as usize + at.0) * stride;
    pixels[offset..offset + 3].try_into().unwrap()
}

#[test]
fn doc_capture_imports_the_viewport_and_captures_the_first_element_and_page() {
    let f = Fixture::new();
    let web = Web::new();
    let body = doc(&f, "capture");
    let [import, element, full_page] = commands(section(&body, "Capture a page or element"));
    let imported = web.run(&f, &import);
    assert_fields(
        &imported,
        &json!({
            "/status":200, "/title":"First page", "/width":2880, "/height":1800
        }),
    );
    let media = imported["media"].as_str().unwrap();
    assert_eq!(f.source()["project"]["media"][media]["type"], "image");
    assert_eq!(f.source()["project"]["media"][media]["width"], 2880);
    assert_eq!(capture_pixel(&f, &imported, (10, 10)), [255, 0, 0]);
    assert_eq!(capture_pixel(&f, &imported, (10, 210)), [255, 255, 255]);

    let heading = web.run(&f, &element);
    assert_fields(
        &heading,
        &json!({
            "/path":"heading.png", "/status":200, "/width":40, "/height":30
        }),
    );
    assert_eq!(capture_pixel(&f, &heading, (5, 5)), [0, 128, 0]);

    let page = web.run(&f, &full_page);
    assert_fields(
        &page,
        &json!({"/path":"page.png", "/width":390, "/height":480}),
    );
    assert_eq!(capture_pixel(&f, &page, (100, 470)), [0, 0, 255]);
    assert_eq!(capture_pixel(&f, &page, (5, 415)), [255, 255, 0]);

    let [batch] = commands(section(&body, "Capture more than one link"));
    let targets = web.run(&f, &batch);
    let shots = targets["captures"].as_array().unwrap();
    assert_eq!(shots.len(), 2);
    assert_eq!(shots[0]["title"], "First page");
    assert_eq!(shots[1]["title"], "Second page");
    let folder = f.path("captures");
    assert!(
        shots
            .iter()
            .all(|s| f.path(s["path"].as_str().unwrap()).starts_with(&folder))
    );
    assert_eq!(capture_pixel(&f, &shots[0], (10, 210)), [0, 0, 0]);
    assert_eq!(capture_pixel(&f, &shots[1], (10, 10)), [255, 0, 255]);
}

#[test]
fn capture_fixture_waits_for_complete_http_headers() {
    use std::net::{Shutdown, TcpStream};

    let web = Web::new();
    let address = web.url.strip_prefix("http://").unwrap();
    let exchange = |request: &[u8]| {
        let mut stream = TcpStream::connect(address).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        stream.write_all(request).unwrap();
        stream.shutdown(Shutdown::Write).unwrap();
        let mut reply = Vec::new();
        stream.read_to_end(&mut reply).unwrap();
        reply
    };
    assert!(exchange(b"").is_empty(), "an idle connection received a response");
    assert!(exchange(b"GET /unavailable HTTP/1.1\r\nHost: fixture\r\n").is_empty(),
        "the fixture replied before receiving all headers");
    assert!(exchange(b"GET /unavailable HTTP/1.1\r\nHost: fixture\r\n\r\n")
        .starts_with(b"HTTP/1.1 404 Not Found\r\n"));
}

#[test]
fn doc_capture_keeps_the_http_error_image_and_starts_without_cookies() {
    let f = Fixture::new();
    let web = Web::new();
    let body = doc(&f, "capture");
    let [first, second] = commands(section(&body, "Inspect an error page"));
    let a = web.run(&f, &first);
    assert_fields(&a, &json!({"/status":404, "/title":"Fixture error"}));
    assert_eq!(capture_pixel(&f, &a, (5, 5)), [0, 255, 255]);
    let first_path = f.path(a["path"].as_str().unwrap());
    let first_bytes = fs::read(&first_path).unwrap();
    let b = web.run(&f, &second);
    assert_fields(&b, &json!({"/status":404, "/title":"Fixture error"}));
    assert_eq!(capture_pixel(&f, &b, (5, 5)), [0, 255, 255]);
    let stem = first_path.file_stem().unwrap().to_str().unwrap();
    assert_eq!(
        f.path(b["path"].as_str().unwrap()),
        f.path(&format!("{stem}-2.png"))
    );
    assert_eq!(fs::read(first_path).unwrap(), first_bytes);
}

#[test]
fn doc_capture_into_a_project_fails_on_an_http_error_and_adds_nothing() {
    let f = Fixture::new();
    let web = Web::new();
    let before = f.source()["project"]["media"].clone();
    let media_dir = f.project.join("media");
    let files = || fs::read_dir(&media_dir).map(|d| d.count()).unwrap_or(0);
    let count = files();
    let url = format!("{}/unavailable", web.url);
    let out = run(f.command().args(["--json", "capture", &url, "--project"]).arg(&f.project), None);
    assert!(!out.status.success(), "a 404 page was added to the project");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("returned HTTP 404") && stderr.contains("nothing was captured"), "{stderr}");
    assert_eq!(f.source()["project"]["media"], before);
    assert_eq!(files(), count, "the error page reached the media folder");
}

#[test]
fn doc_project_listing_and_rename_keep_the_path_and_resolve_the_new_name() {
    let f = Fixture::new();
    let body = doc(&f, "project");
    let [list, show, rename, by_name] = commands(section(&body, "Find and rename a project"));
    let id = f.source()["project"]["id"].as_str().unwrap().to_owned();
    let modified = std::time::UNIX_EPOCH + Duration::from_secs(1_710_000_000);
    File::open(f.project.join("project.json"))
        .unwrap()
        .set_times(fs::FileTimes::new().set_modified(modified))
        .unwrap();
    assert_fields(
        &list.json(&f),
        &json!({
            "/projects":{"len":1}, "/projects/0/name":"clip", "/projects/0/id":id,
            "/projects/0/modified":1_710_000_000, "/projects/0/media_count":1, "/projects/0/path":f.project
        }),
    );
    assert_fields(&show.json(&f), &json!({"/name":"clip","/path":f.project}));
    assert_fields(
        &rename.json(&f),
        &json!({"/name":"First cut","/project":f.project}),
    );
    assert_fields(
        &by_name.json(&f),
        &json!({"/name":"First cut","/path":f.project}),
    );
    assert_eq!(list.json(&f)["projects"][0]["name"], "First cut");
    let by_id = by_name.output(&f, |arg| {
        if arg == "first cut" {
            id.clone()
        } else {
            arg.to_owned()
        }
    });
    assert_eq!(
        parse_json(&passed(by_id))["path"],
        f.project.to_str().unwrap()
    );
    f.json(&["project", "create", "First cut"]);
    let ambiguous = by_name.output(&f, str::to_owned);
    assert_eq!(ambiguous.status.code(), Some(2), "{ambiguous:?}");
    assert!(
        String::from_utf8_lossy(&ambiguous.stderr).contains("is ambiguous"),
        "{ambiguous:?}"
    );
    // An exact ID still selects its bundle when another project uses that
    // spelling as both its folder and its display name.
    f.json(&["project", "create", &id]);
    assert_eq!(f.json(&["project", "show", &id])["path"], json!(f.project));

    // An explicit path wins even when the directory name is another project's ID.
    let path = f.path(&format!("library/{id}.plastic"));
    assert_eq!(
        f.json(&["project", "show", path.to_str().unwrap()])["path"],
        json!(path)
    );

    // Discovery must not recover transactions or create locks in other bundles.
    let unrelated = f.path("library/recovery.plastic");
    fs::create_dir(&unrelated).unwrap();
    fs::copy(path.join("project.json"), unrelated.join("project.json")).unwrap();
    let journal = unrelated.join(".project-transaction.json");
    fs::write(&journal, "unreadable transaction").unwrap();
    assert_eq!(f.json(&["project", "show", &id])["path"], json!(f.project));
    assert!(!unrelated.join(".project.lock").exists());
    assert_eq!(fs::read_to_string(journal).unwrap(), "unreadable transaction");

    let duplicate = f.path("library/duplicate.plastic");
    fs::create_dir(&duplicate).unwrap();
    fs::copy(f.project.join("project.json"), duplicate.join("project.json")).unwrap();
    let duplicate_id = f.output(&["project", "show", &id], None);
    assert_eq!(duplicate_id.status.code(), Some(2), "{duplicate_id:?}");
    let error = String::from_utf8_lossy(&duplicate_id.stderr);
    assert!(error.contains("is ambiguous"), "{error}");
    assert!(error.contains(f.project.to_str().unwrap()), "{error}");
    assert!(error.contains(duplicate.to_str().unwrap()), "{error}");
    assert!(!error.contains(path.to_str().unwrap()), "{error}");

    f.json(&["project", "create", "Path before ID", "--out", &id]);
    assert_eq!(f.json(&["project", "show", &id])["path"], json!(f.path(&id)));
}

#[test]
fn doc_project_save_as_copies_present_media_and_reports_missing_media() {
    let f = Fixture::new();
    f.json(&["media", "add", "$project", "still.png", "--id", "badge"]);
    f.json(&["media", "relink", "$project", "badge", "still.png"]);
    fs::rename(f.path("still.png"), f.path("offline.png")).unwrap();
    let before = f.source();
    let body = doc(&f, "project");
    let [save] = commands(section(&body, "Share a local bundle"));
    assert_fields(
        &save.json(&f),
        &json!({
            "/out":"./portable.plastic", "/copied":1,
            "/missing":["badge"], "/unresolved_after_reopen":["badge"]
        }),
    );
    assert_eq!(
        fs::read(f.path("portable.plastic/media/source.mp4")).unwrap(),
        fs::read(f.path("clip.mp4")).unwrap()
    );
    let copy = f.json(&["source", "print", "./portable.plastic"]);
    assert_eq!(
        copy["project"]["media"]["source"]["path"],
        "media/source.mp4"
    );
    assert_eq!(copy["project"]["tracks"], before["project"]["tracks"]);
    assert_eq!(f.source(), before);
}

#[test]
fn doc_media_downloads_then_lists_the_project_asset() {
    let f = Fixture::new();
    let http = HttpFixture::new();
    let body = doc(&f, "media");
    let [add, list] = commands(section(&body, "Add a direct link"));
    let out = add.output(&f, |word| match word {
        "https://example.com/clip.mp4" => http.expand("$url/clip.mp4"),
        other => other.to_owned(),
    });
    assert_eq!(parse_json(&passed(out))["media"], "clip");
    assert_fields(
        &list.json(&f),
        &json!({
            "/media":{"len":2}, "/media/0/id":"clip","/media/0/exists":true,"/media/0/items":0
        }),
    );
    assert_eq!(
        fs::read(f.project.join("media/clip.mp4")).unwrap(),
        fs::read(f.path("clip.mp4")).unwrap()
    );
}

#[test]
fn doc_download_preserves_a_quoted_query_and_imports_the_file() {
    let f = Fixture::new();
    let source = fs::read(f.path("clip.mp4")).unwrap();
    let http = Web::with_media(Some(source.clone()));
    let body = doc(&f, "download");
    let [directory, file, add] = commands(section(&body, "Download and import a direct link"));
    let run = |cmd: Example<'_>| {
        parse_json(&passed(cmd.output(&f, |arg| {
            arg.replace("https://example.com/", &format!("{}/", http.url))
        })))
    };
    let before = f.source();
    assert_eq!(run(directory)["files"], json!(["downloads/clip.mp4"]));
    assert_eq!(fs::read(f.path("downloads/clip.mp4")).unwrap(), source);
    assert_eq!(run(file)["files"], json!(["saved.mp4"]));
    assert_eq!(fs::read(f.path("saved.mp4")).unwrap(), source);
    assert_eq!(f.source(), before);
    assert_eq!(run(add)["media"], "clip");
    assert_eq!(fs::read(f.project.join("media/clip.mp4")).unwrap(), source);
    let after = f.source();
    assert_eq!(after["project"]["media"]["clip"]["path"], "media/clip.mp4");
    assert_eq!(after["project"]["tracks"], before["project"]["tracks"]);
}

#[test]
fn doc_media_repairs_a_missing_timeline_source_by_filename() {
    let f = Fixture::new();
    f.json(&["media", "add", "$project", "still.png", "--id", "present"]);
    let before = f.source();
    let replacement = f.path("new-location/nested/clip.mp4");
    fs::create_dir_all(replacement.parent().unwrap()).unwrap();
    fs::rename(f.path("clip.mp4"), &replacement).unwrap();

    let body = doc(&f, "media");
    let [relink, verify] = commands(section(&body, "Repair a missing source"));
    let failed = verify.output(&f, str::to_owned);
    assert_eq!(failed.status.code(), Some(1), "{failed:?}");
    assert_fields(
        &parse_json(std::str::from_utf8(&failed.stdout).unwrap()),
        &json!({"/ok":false,"/problems/0":{"contains":"media source file is missing"}}),
    );
    assert_fields(
        &relink.json(&f),
        &json!({"/relinked":[{"id":"source","path":replacement}],"/skipped":[]}),
    );
    assert_fields(&verify.json(&f), &json!({"/ok":true,"/problems":[]}));
    let repaired = f.source();
    assert_eq!(
        repaired["project"]["media"]["source"]["path"],
        json!(replacement)
    );
    assert_eq!(
        repaired["project"]["media"]["present"],
        before["project"]["media"]["present"]
    );
    assert_eq!(repaired["project"]["tracks"], before["project"]["tracks"]);
}

fn decoded(f: &Fixture, at: &str, filter: &str, frames: &str, pixel_type: &str) -> Vec<u8> {
    decode_file(f.path("clip.mp4"), at, filter, frames, pixel_type)
}

fn decode_file(path: std::path::PathBuf, at: &str, filter: &str, frames: &str, pixel_type: &str) -> Vec<u8> {
    let out = run(
        Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-ss", at, "-i"])
            .arg(path)
            .args([
                "-an",
                "-vf",
                filter,
                "-frames:v",
                frames,
                "-threads",
                "1",
                "-f",
                "rawvideo",
                "-pix_fmt",
                pixel_type,
                "-",
            ]),
        None,
    );
    assert!(out.status.success(), "{out:?}");
    out.stdout
}

#[test]
fn doc_media_imports_references_and_bundle_copies() {
    let f = Fixture::new();
    let body = doc(&f, "media");
    let [list, interview, angles, archive, probe] = commands(&body);
    let target = support::repo().join("target");
    let outside = support::Scratch(target.join(f.dir.0.file_name().unwrap()).with_extension("references"));
    fs::create_dir(&outside.0).unwrap();
    let bytes = fs::read(f.path("clip.mp4")).unwrap();
    for name in ["interview.mov", "angle-a.mov", "angle-b.mov", "archive.mov"] {
        fs::write(outside.0.join(name), &bytes).unwrap();
    }
    let outside_example = |example: Example<'_>| parse_json(&passed(run(
        f.command().current_dir(&outside.0).arg("--json")
            .args(example.args.iter().map(|arg| f.expand(arg))),
        None,
    )));
    assert_fields(&list.json(&f), &json!({
        "/media/0/id":"source", "/media/0/path":f.path("clip.mp4"),
        "/media/0/exists":true, "/media/0/items":1
    }));
    assert_eq!(outside_example(interview), json!({"media":"interview","item":null,"storage":"reference"}));
    assert_eq!(outside_example(angles), json!({"ok":true,"skipped":[],"added":[
        {"media":"angle-a","item":null,"storage":"reference"},
        {"media":"angle-b","item":null,"storage":"reference"}
    ]}));
    assert_eq!(outside_example(archive), json!({"media":"archive","item":null,"storage":"bundle"}));
    assert_fields(&outside_example(probe), &json!({"/kind":"video","/duration":3,"/video/avg_fps":24}));
    for name in ["archive", "angle-a"] {
        fs::rename(outside.0.join(format!("{name}.mov")), outside.0.join(format!("{name}-offline.mov"))).unwrap();
    }
    let listed = list.json(&f);
    let media = |id: &str| listed["media"].as_array().unwrap().iter()
        .find(|row| row["id"] == id).unwrap();
    assert_fields(media("angle-a"), &json!({"/exists":false, "/path":outside.0.join("angle-a.mov")}));
    assert_fields(media("archive"), &json!({"/exists":true, "/path":f.project.join("media/archive.mov")}));
    assert_eq!(fs::read(f.project.join("media/archive.mov")).unwrap(), bytes);
}

#[test]
fn doc_media_crops_the_upright_frame_and_defaults_to_rgb() {
    let f = Fixture::new();
    let body = doc(&f, "media");
    let [frame, range] = commands(section(&body, "Read a rotated clip"));
    passed(run(Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-display_rotation", "90", "-i"])
        .arg(f.path("clip.mp4"))
        .args(["-c", "copy"]).arg(f.path("portrait.mp4")), None));
    f.json(&["media", "add", "$project", "portrait.mp4"]);
    let crop = "crop=16:12:7:11:exact=1";
    let upright = format!("transpose=cclock,{crop},scale=16:12");
    let pixels = decoded(&f, "0.5", &upright, "1", "rgb24");
    assert_ne!(pixels, decoded(&f, "0.5", crop, "1", "rgb24"));
    assert_fields(&frame.json(&f), &json!({"/width":16,"/height":12,"/format":"rgb","/bytes":576}));
    assert_eq!(fs::read(f.path("portrait.rgb")).unwrap(), pixels);
    let run = decoded(
        &f, "0.5", &format!("fps=2:eof_action=pass,{upright}"), "2", "rgb24",
    );
    assert_fields(&range.json(&f), &json!({"/width":16,"/height":12,"/format":"rgb","/count":2,"/bytes":1152}));
    assert_eq!(fs::read(f.path("portrait-run.rgb")).unwrap(), run);
}

#[test]
fn doc_proxy_builds_only_the_selected_videos_and_lists_status_changes() {
    let f = Fixture::new();
    let body = doc(&f, "proxy");
    let [before, build, ready, remove, final_list] =
        commands(section(&body, "Build proxies for two selected videos"));
    for (name, color) in [("camera", "red"), ("camera-b", "blue")] {
        let file = format!("{name}.mp4");
        passed(run(Command::new("ffmpeg").args([
            "-nostdin", "-v", "error", "-f", "lavfi", "-i", &format!("color={color}:s=1440x810:r=24"),
            "-frames:v", "2", "-threads", "1",
        ]).arg(f.path(&file)), None));
        f.json(&["media", "add", "$project", &file, "--id", name]);
    }
    let listing = |report: Value| -> BTreeMap<String, String> {
        report["media"].as_array().unwrap().iter().map(|row| (
            row["id"].as_str().unwrap().to_owned(),
            row["proxy_status"]["state"].as_str().unwrap().to_owned(),
        )).collect()
    };
    let expected = |camera: &str, camera_b: &str| BTreeMap::from([
        ("camera".into(), camera.into()), ("camera-b".into(), camera_b.into()),
        ("source".into(), "none".into()),
    ]);
    assert_eq!(listing(before.json(&f)), expected("none", "none"));
    let bad = f.output(&["media", "proxy", "$project", "camera", "not-a-camera"], None);
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("unknown media not-a-camera"));
    assert_eq!(listing(before.json(&f)), expected("none", "none"));
    let built = build.json(&f);
    assert_fields(&built, &json!({
        "/media":{"len":2}, "/media/0/id":"camera-b","/media/1/id":"camera",
        "/media/0/proxy_status/resolution":720,"/media/1/proxy_status/resolution":720
    }));
    for (row, channel) in built["media"].as_array().unwrap().iter().zip([2, 0]) {
        let path = row["proxy_status"]["path"].as_str().unwrap();
        assert_fields(&ffprobe(Path::new(path)), &json!({
            "/streams":{"len":1},
            "/streams/0/codec_name":"prores","/streams/0/profile":"Proxy",
            "/streams/0/width":1280,"/streams/0/height":720
        }));
        let rgb = decode_file(path.into(), "0", "crop=2:2:0:0", "1", "rgb24");
        assert_eq!(rgb.len(), 12);
        for pixel in rgb.as_chunks::<3>().0 {
            assert!(pixel[channel] >= 240
                && pixel[(channel + 1) % 3] <= 24
                && pixel[(channel + 2) % 3] <= 24,
                "wrong source for {}: {pixel:?}", row["id"]);
        }
    }
    assert_eq!(listing(ready.json(&f)), expected("ready", "ready"));
    assert_eq!(remove.json(&f)["media"][0]["removed"], 1);
    assert_eq!(listing(final_list.json(&f)), expected("none", "ready"));
}

#[test]
fn doc_media_writes_mattes_and_reuses_only_the_same_stretch() {
    let f = Fixture::new();
    let body = doc(&f, "media");
    let [first, repeat, later, soft, other, fresh, still, cutout] = commands(section(&body, "Make video and still mattes"));
    let portrait = portrait_fixture();
    passed(run(Command::new("ffmpeg").args([
        "-nostdin", "-v", "error", "-f", "lavfi", "-i", "color=black:s=320x180:r=24:d=1.5", "-i",
    ]).arg(portrait).args([
        "-filter_complex", "[0:v][1:v]overlay=enable='lt(t,0.4)'",
        "-pix_fmt", "yuv420p", "-threads", "1",
    ]).arg(f.path("interview.mp4")), None));
    f.json(&["media", "add", "$project", "interview.mp4"]);
    passed(run(Command::new("ffmpeg").args([
        "-nostdin", "-v", "error", "-f", "lavfi", "-i", "color=black:s=320x180:r=24:d=1",
        "-pix_fmt", "yuv420p", "-threads", "1",
    ]).arg(f.path("second-camera.mp4")), None));
    f.json(&["media", "add", "$project", "second-camera.mp4"]);
    solid_png(&f, "portrait.png", [0, 0, 0]);
    f.json(&["media", "add", "$project", "portrait.png"]);
    let before = f.source();
    let listed = f.json(&["media", "ls", "$project"]);
    for (example, out, source, at, count, cached, occlusion, person) in [
        (first, "mask.mkv", "interview.mp4", 0.125, 4, false, true, true),
        (repeat, "cached.mkv", "interview.mp4", 0.125, 4, true, true, true),
        (later, "later.mkv", "interview.mp4", 1.0, 7, false, true, false),
        (soft, "soft.mkv", "interview.mp4", 0.125, 4, false, false, true),
        (other, "second-mask.mkv", "second-camera.mp4", 0.125, 4, false, true, false),
        (fresh, "fresh.mkv", "interview.mp4", 0.125, 4, false, true, true),
    ] {
        let report = example.json(&f);
        let stored = listed["media"].as_array().unwrap().iter().find(|m| m["name"] == source).unwrap();
        assert_eq!(stored["path"], json!(f.project.join("media").join(source)));
        assert_fields(&report, &json!({
            "/out":out, "/source":stored["path"], "/first":at, "/frames":count,
            "/cached":cached, "/fast":true, "/occlusion":occlusion, "/cutout":false
        }));
        // Temp inputs are copied into the bundle on import (#54), so the matte reads the bundle-owned copy.
        let reported = fs::canonicalize(report["source"].as_str().expect("source path")).unwrap();
        let bundle = fs::canonicalize(&f.project).unwrap();
        assert!(reported.starts_with(&bundle), "{out}: source {} is outside the bundle", reported.display());
        assert_eq!(fs::read(&reported).unwrap(), fs::read(f.path(source)).unwrap(), "{out}: bundle copy differs from the input");
        if occlusion {
            assert_eq!(report["subjectShare"], if person { 1.0 } else { 0.0 }, "{out}");
        }
        let gray = decode_file(f.path(out), "0", "null", &count.to_string(), "gray");
        assert_eq!(gray.len(), 320 * 180 * count);
        for frame in gray.as_chunks::<{ 320 * 180 }>().0 {
            if person {
                assert!(frame[PORTRAIT_FACE] >= 250, "{out}: the person is missing");
                assert!(frame[PORTRAIT_BACKGROUND] <= 5, "{out}: the background is visible");
                assert_eq!(frame.iter().any(|&pixel| (1..255).contains(&pixel)), !occlusion,
                    "{out}: only soft masks should have intermediate values");
            } else {
                assert!(frame.iter().all(|&pixel| pixel == 0), "{out}: expected a blank mask");
            }
        }
    }
    assert_eq!(fs::read(f.path("mask.mkv")).unwrap(), fs::read(f.path("cached.mkv")).unwrap());
    let mask = still.json(&f);
    assert_fields(&mask, &json!({"/out":"portrait-mask.png","/cached":false,"/first":0,"/frames":1,"/cutout":false}));
    let (w, h, pixels) = png_pixels(&fs::read(f.path("portrait-mask.png")).unwrap());
    assert!(w > 0 && h > 0 && pixels.iter().all(|&p| p == 0));
    assert_fields(&cutout.json(&f), &json!({"/out":"speaker.png","/cached":false,"/first":0,"/frames":1,"/cutout":true}));
    let (cw, ch, rgba) = png_pixels(&fs::read(f.path("speaker.png")).unwrap());
    assert_eq!((cw, ch, rgba.len()), (w, h, 4 * w as usize * h as usize));
    assert!(rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 0));
    assert_eq!(f.source(), before);
}

const PORTRAIT_FACE: usize = 95 * 320 + 150;
const PORTRAIT_BACKGROUND: usize = 90 * 320 + 10;

fn portrait_fixture() -> std::path::PathBuf {
    support::repo().join("crates/plastic-render/tests/fixtures/source-matte-person.png")
}

#[test]
fn doc_media_mattes_keep_the_person_and_remove_the_background() {
    let f = Fixture::new();
    let body = doc(&f, "media");
    let [matte, cutout] = commands(section(&body, "Check the foreground and background"));
    fs::copy(portrait_fixture(), f.path("portrait.png")).unwrap();
    passed(run(Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-framerate", "24", "-loop", "1", "-i"])
        .arg(f.path("portrait.png"))
        .args(["-t", "1", "-threads", "1", "-pix_fmt", "yuv420p"])
        .arg(f.path("interview.mp4")), None));
    f.json(&["media", "add", "$project", "interview.mp4"]);
    f.json(&["media", "add", "$project", "portrait.png"]);
    let before = f.source();
    assert_fields(&matte.json(&f), &json!({
        "/out":"hard.mkv", "/first":0.125, "/frames":4, "/subjectShare":1.0, "/occlusion":true
    }));
    let gray = decode_file(f.path("hard.mkv"), "0", "null", "4", "gray");
    let (frames, tail) = gray.as_chunks::<{ 320 * 180 }>();
    assert!(tail.is_empty());
    assert_eq!(frames.len(), 4);
    for frame in frames {
        assert_eq!(frame[PORTRAIT_FACE], 255, "the subject must be white");
        assert_eq!(frame[PORTRAIT_BACKGROUND], 0, "the background must be black");
        assert!(frame.iter().all(|&pixel| matches!(pixel, 0 | 255)));
    }
    assert_fields(&cutout.json(&f), &json!({"/out":"foreground.png", "/cutout":true}));
    let (w, h, rgba) = png_pixels(&fs::read(f.path("foreground.png")).unwrap());
    assert_eq!((w, h, rgba.len()), (320, 180, 320 * 180 * 4));
    let (pixels, _) = rgba.as_chunks::<4>();
    assert!(pixels[PORTRAIT_FACE][3] >= 250, "the subject must stay opaque");
    assert_eq!(pixels[PORTRAIT_BACKGROUND][3], 0, "the background must be transparent");
    let original = decode_file(f.path("portrait.png"), "0", "null", "1", "rgb24");
    assert_eq!(pixels[PORTRAIT_FACE][..3], original.as_chunks::<3>().0[PORTRAIT_FACE],
        "the cutout must preserve the subject's color");
    assert_eq!(f.source(), before);
}

#[test]
fn doc_media_reads_last_frame_ordered_tiles_luma_and_cut_times() {
    let f = Fixture::new();
    interview_fixture(&f);
    let body = doc(&f, "media");
    let [probe, grab, strip, levels, scenes] = commands(section(&body, "Inspect source frames"));
    assert_fields(
        &probe.json(&f),
        &json!({
            "/kind":"video", "/path":f.path("clip.mp4"), "/duration":3,
            "/video/avg_fps":24, "/video/codec":"h264", "/audio/codec":"aac"
        }),
    );
    let last = grab.json(&f);
    assert_fields(
        &last,
        &json!({"/out":"last.png","/at":{"range":[2.958,2.959]},"/format":"png"}),
    );
    let (w, h, pixels) = png_pixels(&fs::read(f.path("last.png")).unwrap());
    assert_eq!((w, h), (160, 90));
    assert_eq!(
        pixels,
        decoded(&f, "2.958333", "scale=160:90", "1", "rgb24")
    );
    let times = vec![2.5, 0.5, 1.5];
    assert_eq!(strip.json(&f)["times"], json!(times));
    expected::assert_tiles(
        &f,
        &fs::read(f.path("strip.png")).unwrap(),
        &expected::Tiles {
            width: 80,
            columns: 2,
            times,
        },
    );
    let mut luma = decoded(&f, "2.5", "scale=160:90", "1", "gray");
    luma.sort_unstable();
    let measured = levels.json(&f);
    assert_fields(&measured, &json!({"/at":2.5,"/deciles":{"len":11}}));
    for (i, actual) in measured["deciles"].as_array().unwrap().iter().enumerate() {
        let expected = f64::from(luma[(luma.len() - 1) * i / 10]) / 255.0;
        let actual = actual.as_f64().unwrap();
        assert!(
            (actual - expected).abs() < 1e-12,
            "decile {i}: {actual} != {expected}"
        );
    }
    assert_eq!(scenes.json(&f)["cuts"], json!([1.5]));
}

#[test]
fn doc_media_reuses_scene_cuts_only_for_the_same_source_and_threshold() {
    let f = Fixture::new();
    interview_fixture(&f);
    let body = doc(&f, "media");
    let [scan, repeat, sensitive] = commands(section(&body, "Reuse scene cuts"));
    let before = f.source();
    assert_eq!(scan.json(&f), json!({"cuts":[1.5], "cached":false}));
    assert_eq!(repeat.json(&f), json!({"cuts":[1.5], "cached":true}));
    fs::copy(f.path("clip.mp4"), f.path("identical.mp4")).unwrap();
    fs::rename(f.path("identical.mp4"), f.path("clip.mp4")).unwrap();
    assert_eq!(repeat.json(&f), json!({"cuts":[1.5], "cached":true}));
    let other = sensitive.json(&f);
    assert_fields(&other, &json!({
        "/cached":false, "/cuts/0":{"range":[0.041,0.042]}, "/cuts/1":{"range":[0.083,0.084]}
    }));
    passed(run(Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-f", "lavfi", "-i", "color=red:s=160x90:r=24:d=3",
            "-c:v", "libx264", "-threads", "1"])
        .arg(f.path("replacement.mp4")), None));
    fs::rename(f.path("replacement.mp4"), f.path("clip.mp4")).unwrap();
    assert_eq!(repeat.json(&f), json!({"cuts":[], "cached":false}));
    assert_eq!(repeat.json(&f), json!({"cuts":[], "cached":true}));
    assert_eq!(f.source(), before);
}

#[test]
fn doc_media_repairs_damaged_scene_cache_with_concurrent_readers() {
    let f = Fixture::new();
    let args = ["media", "scenes", "$project", "source"];
    assert_eq!(f.json(&args), json!({"cuts":[1.5], "cached":false}));
    let path = fs::read_dir(f.project.join(".plastic/scenes")).unwrap()
        .map(|entry| entry.unwrap().path()).find(|path| path.extension().is_some_and(|ext| ext == "json")).unwrap();
    let good = fs::read_to_string(&path).unwrap();
    assert!(good.contains("[1.5]"));
    for damaged in [good.replacen("[1.5]", "[2.5]", 1), good[..good.len() / 2].to_owned()] {
        fs::write(&path, damaged).unwrap();
        let mut argv = vec!["--json".to_owned()];
        argv.extend(args.map(|arg| f.expand(arg)));
        let first = f.command().args(&argv).stdout(std::process::Stdio::piped()).spawn().unwrap();
        let second = f.command().args(&argv).stdout(std::process::Stdio::piped()).spawn().unwrap();
        let mut results = [first, second].map(|child| parse_json(&passed(child.wait_with_output().unwrap())));
        results.sort_by_key(|value| value["cached"].as_bool().unwrap());
        assert_eq!(results, [json!({"cuts":[1.5], "cached":false}), json!({"cuts":[1.5], "cached":true})]);
    }
}

#[test]
fn doc_media_sheet_marks_tenths_and_halfway_points() {
    let f = Fixture::new();
    passed(run(
        Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-f", "lavfi", "-i", "color=black:s=64x36",
                "-frames:v", "1", "-threads", "1"])
            .arg(f.path("grid.png")),
        None,
    ));
    f.json(&["media", "add", "$project", "grid.png", "--id", "grid"]);
    let before = f.source();
    let body = doc(&f, "media");
    let [sheet] = commands(section(&body, "Compare source frames on a grid"));
    assert_eq!(sheet.json(&f), json!({
        "out":"media.png", "media":["grid.png","clip.mp4"], "columns":2, "rows":1
    }));
    let (w, h, pixels) = png_pixels(&fs::read(f.path("media.png")).unwrap());
    assert_eq!(w, 640);
    let stride = pixels.len() / (w * h) as usize;
    let luma = |x, y| pixels[(y * w + x) as usize * stride];
    // Row 27 sits between the first two horizontal rules and below a tile's corner time label.
    assert!(luma(15, 27) < 8, "the space between lines must stay black");
    for i in 1..10 {
        let x = 32 * i;
        let y = 18 * i;
        assert!(luma(x, 27) > 75, "missing vertical rule at {x}");
        assert!(luma(15, y) > 75, "missing horizontal rule at {y}");
    }
    assert!(luma(160, 27) > luma(32, 27) + 50, "vertical halfway rule");
    assert!(luma(15, 90) > luma(15, 18) + 50, "horizontal halfway rule");
    assert_eq!(f.source(), before);
}

#[test]
fn doc_media_writes_raw_stdout_and_stops_the_frame_run_at_eof() {
    let f = Fixture::new();
    interview_fixture(&f);
    let body = doc(&f, "media");
    let [frame, range] = commands(section(&body, "Read raw pixels"));
    let out = frame.output(&f, str::to_owned);
    assert!(out.status.success(), "{out:?}");
    assert_eq!(out.stdout.len(), 16 * 12 * 3);
    assert_eq!(
        out.stdout,
        decoded(
            &f,
            "2.5",
            "crop=16:12:0:0:exact=1,scale=16:12",
            "1",
            "rgb24"
        )
    );
    let report = range.json(&f);
    assert_fields(
        &report,
        &json!({
            "/out":"sampled.gray","/format":"gray","/fps":2,"/from":2,
            "/width":160,"/height":90,"/count":2,"/bytes":28800
        }),
    );
    assert_eq!(
        fs::read(f.path("sampled.gray")).unwrap(),
        decoded(&f, "2", "fps=2:eof_action=pass,scale=160:90", "2", "gray")
    );

    let [rgba, low, high, png] = commands(section(&body, "Resize and encode a frame"));
    let result = rgba.json(&f);
    assert_fields(&result, &json!({"/width":44,"/height":25,"/bytes":4400,"/format":"rgba"}));
    let pixels = fs::read(f.path("resized.rgba")).unwrap();
    let filter = "crop=96:54:8:8:exact=1,scale=44:25:flags=lanczos";
    assert_eq!(pixels, decoded(&f, "0.75", filter, "1", "rgba"));
    assert_ne!(pixels, decoded(&f, "0.75", "crop=96:54:8:8:exact=1,scale=44:25", "1", "rgba"));
    assert!(pixels.as_chunks::<4>().0.iter().all(|pixel| pixel[3] == 255));

    for (example, name) in [(low, "review-low.jpg"), (high, "review-high.jpg")] {
        let jpeg = example.json(&f);
        assert_eq!(jpeg["out"], name);
        assert_fields(&ffprobe(&f.path(name)), &json!({
            "/streams/0/codec_name":"mjpeg", "/streams/0/width":64, "/streams/0/height":36
        }));
    }
    let low = fs::read(f.path("review-low.jpg")).unwrap();
    let high = fs::read(f.path("review-high.jpg")).unwrap();
    assert!(low.len() < high.len(), "JPEG quality did not increase the size");
    let reference = decoded(&f, "0.75", "scale=64:36:flags=area", "1", "rgb24");
    let distortion = |name| {
        let rgb = decode_file(f.path(name), "0", "null", "1", "rgb24");
        assert_eq!(rgb.len(), reference.len());
        rgb.iter()
            .zip(&reference)
            .map(|(&got, &want)| u64::from(got.abs_diff(want)).pow(2))
            .sum::<u64>()
    };
    assert!(
        distortion("review-high.jpg") < distortion("review-low.jpg"),
        "higher JPEG quality must preserve more source detail"
    );
    let lossless = png.json(&f);
    assert_fields(&lossless, &json!({"/width":64,"/height":36,"/format":"png","/out":"review.png"}));
    assert_fields(&ffprobe(&f.path("review.png")), &json!({
        "/streams/0/codec_name":"png","/streams/0/width":64,"/streams/0/height":36
    }));
    assert_eq!(decode_file(f.path("review.png"), "0", "null", "1", "rgb24"),
        decoded(&f, "0.75", "scale=64:36:flags=bicubic", "1", "rgb24"));
    for (flags, message) in [
        (["--at", "0.25"], "--at"),
        (["--quality", "1"], "--quality"),
    ] {
        let mut args = vec!["media", "frames", "$project", "interview", "--fps", "2",
            "--count", "2", "--out", "invalid.rgb"];
        args.extend(flags);
        let failure = f.output(&args, None);
        assert!(!failure.status.success());
        assert!(String::from_utf8_lossy(&failure.stderr).contains(message), "{failure:?}");
        assert!(!f.path("invalid.rgb").exists());
    }
    for (args, error) in [
        (&["frame", "$project", "interview", "--format", "png", "--quality", "1", "--out", "invalid.png"][..], "--quality is for JPEG only"),
        (&["frames", "$project", "interview", "--fps", "2", "--count", "2"][..], "a frame run needs --out"),
        (&["frames", "$project", "interview", "--fps", "2", "--count", "2", "--format", "png", "--out", "invalid.png"][..], "a frame run needs rgb, rgba, or gray"),
    ] {
        let mut command = vec!["media"];
        command.extend_from_slice(args);
        let result = f.output(&command, None);
        assert!(!result.status.success(), "{command:?}: {result:?}");
        assert!(String::from_utf8_lossy(&result.stderr).contains(error), "{result:?}");
        assert!(!f.path("invalid.png").exists());
    }
}

use super::{Example, Fixture, commands, doc, frame_pixels, parse_json, passed, run, section};
use serde_json::{Value, json};
use std::{fs, os::unix::fs::PermissionsExt, process::Command};

pub(super) fn masked_plate(f: &Fixture) -> std::ffi::OsString {
    passed(run(
        Command::new("ffmpeg").current_dir(&f.dir.0).args([
            "-nostdin",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=0x234567:s=320x180:r=30:d=6",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=48000:duration=6",
            "-c:v",
            "libx264",
            "-threads",
            "1",
            "-c:a",
            "aac",
            "plate.mp4",
        ]),
        None,
    ));
    let mut source = f.source();
    source["project"]["canvas"]["width"] = json!(320);
    source["project"]["canvas"]["height"] = json!(180);
    source["project"]["canvas"]["fps"] = json!(30);
    f.write("canvas.json", &source.to_string());
    assert_eq!(
        f.json(&["source", "apply", "$project", "canvas.json"])["applied"],
        true
    );
    timeline(f, "");
    // Substitute only the Vision inference output. Encoding, bindings and compositing are real.
    let mask: Vec<_> = (0..320 * 180)
        .map(|i| if i % 320 < 160 { 255 } else { 0 })
        .collect();
    fs::write(f.path("home/mask.gray"), mask).unwrap();
    for (file, script) in [
        (
            "bin/swiftc",
            "#!/bin/bash\nset -euo pipefail\nfor output do :; done\n/bin/cp \"$HOME/fixture-vision\" \"$output\"\n",
        ),
        (
            "home/fixture-vision",
            r#"#!/bin/bash
set -euo pipefail
test "$4" = 320
test "$5" = 180
n=$(/usr/bin/awk -v from="$2" -v to="$3" 'BEGIN { print int((to-from)*30+0.5) }')
printf '%s\n' inference >> "$HOME/inferences"
printf 'first %s frames %s\n' "$2" "$n" >&2
while [ "$n" -gt 0 ]; do
    /bin/cat "$HOME/mask.gray"
    n=$((n-1))
done
"#,
        ),
    ] {
        f.write(file, script);
        fs::set_permissions(f.path(file), fs::Permissions::from_mode(0o755)).unwrap();
    }
    std::env::join_paths(
        std::iter::once(f.path("bin"))
            .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())),
    )
    .unwrap()
}

pub(super) fn timeline(f: &Fixture, overlay: &str) {
    f.write(
        "timeline.tsx",
        &format!(
            r#"<timeline>
        {overlay}
        <track id="picture"><clip id="clip" src="./plate.mp4" start={{0}} end={{6}} /></track>
    </timeline>"#
        ),
    );
    if overlay.is_empty() {
        assert_eq!(
            f.json(&["source", "apply", "$project", "timeline.tsx"])["applied"],
            true
        );
    }
}

pub(super) fn with_vision(f: &Fixture, example: &Example<'_>, path: &std::ffi::OsStr) -> Value {
    parse_json(&passed(run(
        f.command()
            .env("PATH", path)
            .arg("--json")
            .args(example.args.iter().map(|arg| f.expand(arg))),
        None,
    )))
}

fn sample(f: &Fixture, look: &Example<'_>) -> Vec<u8> {
    let report = look.json(f);
    let (w, h, pixels) = frame_pixels(f, &report, 1);
    assert_eq!((w, h), (320, 180));
    assert_eq!(report["frames"][1]["at"], 3.5);
    pixels
}

fn assert_partial_cover(plate: &[u8], front: &[u8], behind: &[u8]) {
    let mut covered = 0;
    let mut visible = 0;
    for (i, ((plate, front), behind)) in plate
        .as_chunks::<4>()
        .0
        .iter()
        .zip(front.as_chunks::<4>().0)
        .zip(behind.as_chunks::<4>().0)
        .enumerate()
    {
        if plate == front {
            assert_eq!(
                behind, plate,
                "occlusion changed the original background at {i}"
            );
        } else if i % 320 < 155 && behind == plate {
            covered += 1;
        } else if i % 320 > 164 && behind == front {
            visible += 1;
        }
    }
    assert!(
        covered > 100 && visible > 100,
        "{covered} covered, {visible} visible"
    );
}

#[test]
fn n2_synced_captions_save_and_reuse_the_subject_matte() {
    let f = Fixture::new();
    let vision = masked_plate(&f);
    let body = doc(&f, "behind-subject-compositing");
    let [captions, look] = commands(section(&body, "Synced captions"));
    let bare = sample(&f, &look);
    let media = f.source()["project"]["tracks"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|track| track["items"].as_array().unwrap())
        .find(|item| item["id"] == "clip")
        .unwrap()["media"]
        .clone();
    f.write(
        "library/demo.plastic/transcript.json",
        &json!([
            {"text":"Make", "start":2.5, "end":3.0,"media":media,"src":[2.5,3.0]},
            {"text":"space", "start":3.0, "end":3.75,"media":media,"src":[3.0,3.75]},
            {"text":"here", "start":3.75, "end":4.5,"media":media,"src":[3.75,4.5]}
        ])
        .to_string(),
    );
    let result = with_vision(&f, &captions, &vision);
    assert_eq!(result["mattes"].as_array().unwrap().len(), 1, "{result}");
    let occluded = sample(&f, &look);
    assert_ne!(occluded, bare);
    let repeated = with_vision(&f, &captions, &vision);
    assert_eq!(repeated["mattes"], json!([]), "{repeated}");
    assert_eq!(
        fs::read_to_string(f.path("home/inferences")).unwrap(),
        "inference\n"
    );
    assert_eq!(sample(&f, &look), occluded);
    // Compare the same caption before any matte binds to it.
    let cutout = &result["mattes"][0]["cutout"];
    assert!(cutout.is_string(), "{result}");
    remove_cutout(&f, cutout);
    let front = sample(&f, &look);
    assert_partial_cover(&bare, &front, &occluded);
}

fn remove_cutout(f: &Fixture, item: &Value) {
    f.write(
        "remove-cutout.json",
        &json!([{"op":"delete","item":item}]).to_string(),
    );
    f.json(&["edit", "$project", "--ops", "remove-cutout.json"]);
}

fn custom_item(heading: &str, file: &str, track: &str) {
    let f = Fixture::new();
    let vision = masked_plate(&f);
    let body = doc(&f, "behind-subject-compositing");
    let guide = section(&body, "Custom captions");
    let [apply, mattes, look, preview] = commands(guide);
    let bare = sample(&f, &look);
    let item = super::super::code_example(section(&body, heading), file).unwrap();
    timeline(
        &f,
        &format!(r#"<track id="overlay" kind="{track}">{item}</track>"#),
    );
    assert_eq!(apply.json(&f)["applied"], true);
    let front = sample(&f, &look);
    let prepared = with_vision(&f, &mattes, &vision);
    assert_eq!(
        prepared["cutouts"].as_array().unwrap().len(),
        1,
        "{prepared}"
    );
    let behind = sample(&f, &look);
    assert_partial_cover(&bare, &front, &behind);
    if track == "caption" {
        let reviewed = preview.json(&f);
        let file = f.path(reviewed["out"].as_str().unwrap());
        let probe = super::ffprobe(&file);
        assert_eq!(probe["streams"][0]["height"], 720, "{probe}");
        assert_eq!(probe["streams"][0]["nb_frames"], "90", "{probe}");
    }
}

#[test]
fn n2_custom_caption_stays_visible_outside_the_subject() {
    custom_item("Custom captions", "caption.tsx", "caption");
}

#[test]
fn n2_code_graphic_keeps_transparency_and_goes_behind_subject() {
    custom_item("Code graphics", "graphic.tsx", "video");
}

#[test]
fn n2_cutout_layers_over_an_ordinary_image() {
    let f = Fixture::new();
    let vision = masked_plate(&f);
    let body = doc(&f, "behind-subject-compositing");
    let [_, look] = commands(section(&body, "Synced captions"));
    let [cutout, print] = commands(section(&body, "Other layers"));
    let bare = sample(&f, &look);
    let result = with_vision(&f, &cutout, &vision);
    assert!(result["frames"].as_u64().unwrap() >= 179, "{result}");
    print.redirect(&f);
    assert_eq!(
        sample(&f, &look),
        bare,
        "a cutout alone must not change the picture"
    );
    let tsx = fs::read_to_string(f.path("timeline.tsx")).unwrap();
    let marker = "    <track id=\"picture\"";
    assert!(tsx.contains(marker), "{tsx}");
    let edit = tsx.replace(
        marker,
        r#"    <track id="image">
        <image id="overlay" src="./still.png" start={2} end={5} />
    </track>
    <track id="picture""#,
    );
    f.write("timeline.tsx", &edit);
    let [apply, _, _, _] = commands(section(&body, "Custom captions"));
    assert_eq!(apply.json(&f)["applied"], true);
    let behind = sample(&f, &look);
    assert!(result["item"].is_string(), "{result}");
    remove_cutout(&f, &result["item"]);
    let front = sample(&f, &look);
    assert_partial_cover(&bare, &front, &behind);
}

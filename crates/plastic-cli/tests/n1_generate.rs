#[path = "../../../parity/contracts/support.rs"]
mod support;

#[allow(dead_code)]
mod n1_support;

use serde_json::Value;
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::process::{Command, Output};
use support::{Fixture, parse_json, passed, run};

fn png(f: &Fixture, size: (u32, u32)) {
    let out = fs::File::create(f.path("model.png")).unwrap();
    let mut encoder = png::Encoder::new(out, size.0, size.1);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&vec![100; (size.0 * size.1 * 3) as usize])
        .unwrap();
}

fn fake_model(f: &Fixture, ratio: &str, size: (u32, u32)) -> Command {
    png(f, size);
    let mut cmd = f.command();
    cmd.env("PATH", f.path("bin"))
        .env("N1_MODEL_PNG", f.path("model.png"))
        .env("N1_REQUESTED_RATIO", ratio)
        .env_remove("OPENAI_API_KEY");
    cmd
}

fn generate(f: &Fixture, ratio: &str, size: (u32, u32), name: &str, explicit: bool) -> Output {
    let mut cmd = fake_model(f, ratio, size);
    cmd.args(["--json", "generate", "image"])
        .arg(&f.project)
        .args([
            "Draw a plate",
            "--start",
            "4",
            "--duration",
            "1.5",
            "--track",
            "Video",
            "--name",
            name,
        ]);
    if explicit {
        cmd.args(["--aspect", ratio]);
    }
    run(&mut cmd, None)
}

#[test]
fn generate_image_enforces_every_documented_ratio_and_uses_nearest_canvas() {
    let f = Fixture::new();
    f.write("bin/codex", r#"#!/bin/sh
set -eu
case "$*" in
    *"exact aspect $N1_REQUESTED_RATIO "*) ;;
    *) exit 22 ;;
esac
/bin/cp "$N1_MODEL_PNG" generated.png
printf '%s\n' '{"type":"thread.started","thread_id":"fixture"}' '{"type":"turn.started"}' '{"type":"turn.completed","usage":{"input_tokens":1,"cached_input_tokens":0,"output_tokens":1}}'
"#);
    fs::set_permissions(f.path("bin/codex"), fs::Permissions::from_mode(0o755)).unwrap();
    let ffprobe = passed(run(Command::new("/usr/bin/which").arg("ffprobe"), None));
    symlink(ffprobe.trim(), f.path("bin/ffprobe")).unwrap();
    let check_image = |report: Value, size, name| {
        let id = report["item"].as_str().unwrap();
        let src = f.source();
        let item = src["project"]["tracks"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|t| t["items"].as_array().unwrap())
            .find(|it| it["id"] == id)
            .unwrap();
        assert_eq!(item["name"], name);
        let seconds = |key: &str| plastic_core::time::Time(item[key].as_i64().unwrap()).secs();
        assert_eq!((seconds("start"), seconds("end")), (4.0, 5.5));
        let media = item["media"].as_str().unwrap();
        let file = f
            .project
            .join(src["project"]["media"][media]["path"].as_str().unwrap());
        let png = fs::read(file).unwrap();
        let (w, h, _) = support::png_pixels(&png);
        assert_eq!((w, h), size);
        assert_eq!(png, fs::read(f.path("model.png")).unwrap());
    };
    for (ratio, size, name) in [
        ("4:3", (16, 12), "wide"),
        ("3:4", (12, 16), "tall"),
        ("16:9", (32, 18), "landscape"),
        ("9:16", (18, 32), "portrait"),
        ("1:1", (16, 16), "square"),
    ] {
        check_image(
            parse_json(&passed(generate(&f, ratio, size, name, true))),
            size,
            name,
        );
        let response = n1_support::mcp_call_with(
            fake_model(&f, ratio, size),
            "generate_image",
            serde_json::json!({
                "project":f.project, "prompt":"Draw a plate", "start":4, "duration":1.5,
                "track":"Video", "name":name, "aspect":ratio,
            }),
        );
        assert_eq!(response["isError"], false, "{response}");
        check_image(
            parse_json(response["content"][0]["text"].as_str().unwrap()),
            size,
            name,
        );
    }
    for ((width, height), ratio, size) in [
        ((1920, 1080), "16:9", (32, 18)),
        ((1080, 1920), "9:16", (18, 32)),
        ((1000, 1000), "1:1", (16, 16)),
        ((1280, 960), "4:3", (16, 12)),
        ((960, 1280), "3:4", (12, 16)),
        ((800, 1000), "3:4", (12, 16)),
        ((1000, 800), "4:3", (16, 12)),
    ] {
        let mut source = f.source();
        source["project"]["canvas"]["width"] = Value::from(width);
        source["project"]["canvas"]["height"] = Value::from(height);
        f.write("canvas.json", &source.to_string());
        f.json(&["source", "apply", "$project", "canvas.json"]);
        let report = parse_json(&passed(generate(&f, ratio, size, "nearest", false)));
        check_image(report, size, "nearest");
    }
    let before = f.source()["project"].clone();
    let rejected = generate(&f, "4:3", (12, 16), "wrong size", true);
    assert!(!rejected.status.success());
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("expected exact aspect 4:3"));
    assert_eq!(f.source()["project"], before);
}

#[allow(dead_code)]
mod n1_support;
#[path = "../../../parity/contracts/support.rs"]
mod support;

use n1_support::mcp_call;
use serde_json::{Value, json};
use std::fs;
use std::process::Command;
use support::{Fixture, run};

#[test]
fn mcp_recipe_round_trip_reads_text_listing_and_image_and_protects_inputs() {
    let f = Fixture::new();
    f.json(&[
        "recipes",
        "run",
        "match-cut-sfx-edit",
        "--project",
        "$project",
        "--input",
        "media=a,b,c,d",
        "--input",
        "soundtrack=music",
        "--input",
        "effects={}",
    ]);
    let read = |path| mcp_call(&f, "read_recipe", json!({"project":f.project,"path":path}));
    let write = |path, content| {
        mcp_call(
            &f,
            "write_recipe",
            json!({"project":f.project,"path":path,"content":content}),
        )
    };
    let text = |row: &Value| {
        assert_eq!(row["isError"], false, "{row}");
        row["content"][0]["text"].as_str().unwrap().to_owned()
    };
    let recipe = f.project.join("recipe");
    let brief = fs::read_to_string(recipe.join("RECIPE.md")).unwrap();
    assert_eq!(text(&read("recipe/RECIPE.md")), brief);
    let inputs = fs::read_to_string(recipe.join("inputs.json")).unwrap();
    let structure = fs::read_to_string(recipe.join("structure.json")).unwrap();
    assert_eq!(text(&read("recipe/inputs.json")), inputs);
    assert_eq!(text(&read("recipe/structure.json")), structure);
    let listing = read("recipe/");
    let entries = listing["structuredContent"]["entries"].as_array().unwrap();
    for name in ["RECIPE.md", "inputs.json", "structure.json", "templates/"] {
        assert!(entries.contains(&json!(name)), "{listing}");
    }

    fs::copy(f.path("still.png"), recipe.join("art.png")).unwrap();
    let result = read("recipe/art.png");
    assert_eq!(text(&result), "recipe/art.png");
    assert_eq!(result["content"][1]["mimeType"], "image/jpeg");
    let image = run(
        Command::new("/usr/bin/base64").arg("-D"),
        result["content"][1]["data"].as_str(),
    );
    assert!(image.status.success());
    let jpeg = f.path("returned.jpg");
    fs::write(&jpeg, image.stdout).unwrap();
    let decode = run(
        Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-i"])
            .arg(&jpeg)
            .args(["-pix_fmt", "rgb24", "-f", "rawvideo", "-threads", "1", "-"]),
        None,
    );
    assert!(decode.status.success(), "{decode:?}");
    assert_eq!(decode.stdout.len(), 16 * 12 * 3);
    assert!(decode.stdout.iter().all(|&p| p.abs_diff(210) <= 4));

    let manifest = fs::read(f.project.join("project.json")).unwrap();
    for locked in [
        "recipe/RECIPE.md",
        "recipe/structure.json",
        "recipe/inputs.json",
        "recipe/../project.json",
    ] {
        let response = write(locked, "{}");
        assert_eq!(response["isError"], true, "{locked}: {response}");
    }
    assert_eq!(
        fs::read_to_string(recipe.join("inputs.json")).unwrap(),
        inputs
    );
    assert_eq!(
        fs::read_to_string(recipe.join("structure.json")).unwrap(),
        structure
    );
    assert_eq!(fs::read(f.project.join("project.json")).unwrap(), manifest);

    let output = "recipe/work/words.json";
    for contents in [r#"{"words":["old","longer"]}"#, r#"{"words":[]}"#] {
        assert_eq!(text(&write(output, contents)), format!("Wrote {output}."));
        assert_eq!(text(&read(output)), contents);
        assert_eq!(
            fs::read_to_string(recipe.join("work/words.json")).unwrap(),
            contents
        );
    }
    assert_eq!(write(output, "not JSON")["isError"], true);
    assert_eq!(text(&read(output)), r#"{"words":[]}"#);
    for (path, contents) in [
        ("recipe/work/notes.txt", "cut on the beat\n"),
        ("recipe/work/notes.md", "# Edit notes\n"),
    ] {
        assert_eq!(text(&write(path, contents)), format!("Wrote {path}."));
        assert_eq!(text(&read(path)), contents);
    }
    assert_eq!(fs::read_to_string(recipe.join("RECIPE.md")).unwrap(), brief);
}

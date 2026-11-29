use super::n2_audio_reuse::read_pcm;
use super::n2_occlusion::{masked_plate, timeline, with_vision};
use super::n8_docs_audio::amplitude;
use super::{Fixture, commands, decode_file, doc, ffprobe, frame_pixels, passed, run, section};
use serde_json::json;
use std::{fs, process::Command};

fn check_colors(rgba: &[u8], width: usize, height: usize, channels: usize, subject_on_top: bool) {
    let at = |x, y| {
        let i = (y * width + x) * channels;
        <[u8; 3]>::try_from(&rgba[i..i + 3]).unwrap()
    };
    let background = |[r, g, b]: [u8; 3]| r < 65 && (45..90).contains(&g) && (80..125).contains(&b);
    let stripe = |[r, g, b]: [u8; 3]| r < 35 && g > 215 && b < 35;
    let left = at(width / 4, height / 2);
    assert!(
        if subject_on_top {
            background(left)
        } else {
            stripe(left)
        },
        "subject/title overlap: {left:?}"
    );
    let right = at(3 * width / 4, height / 2);
    assert!(stripe(right), "title outside the subject: {right:?}");
    for x in [width / 4, 3 * width / 4] {
        let outside = at(x, height / 6);
        assert!(
            background(outside),
            "untouched source outside title: {outside:?}"
        );
    }
}

#[test]
fn n8_docs_occlusion_previews_with_fallback_then_prepares_and_reuses_the_matte() {
    let f = Fixture::new();
    let vision = masked_plate(&f);
    let guide = doc(&f, "behind-subject-compositing");
    let [apply, _, look, _] = commands(section(&guide, "Custom captions"));
    let [preview, export] = commands(section(&guide, "Review a new occlusion edit"));
    let graphic =
        super::super::code_example(section(&guide, "Code graphics"), "graphic.tsx").unwrap();
    timeline(&f, &format!("<track id=\"overlay\">{graphic}</track>"));
    assert_eq!(apply.json(&f)["applied"], true);
    let saved = f.source();
    let before = look.json(&f);
    let (w, h, front) = frame_pixels(&f, &before, 1);
    assert_eq!((w, h), (320, 180));
    check_colors(&front, 320, 180, 4, false);
    assert_eq!(f.source(), saved, "look must not bind or save a matte");
    assert!(
        !f.path("home/inferences").exists(),
        "look must not call the inference worker"
    );
    let preview = with_vision(&f, &preview, &vision);
    assert_eq!(preview["mattes"].as_array().unwrap().len(), 1, "{preview}");
    let prepared = f.source();
    let (w, h, behind) = frame_pixels(&f, &look.json(&f), 1);
    assert_eq!((w, h), (320, 180));
    check_colors(&behind, 320, 180, 4, true);
    let reviewed = f.path("prepared-review.mp4");
    let probe = ffprobe(&reviewed);
    let (w, h) = (
        probe["streams"][0]["width"].as_u64().unwrap(),
        probe["streams"][0]["height"].as_u64().unwrap(),
    );
    check_colors(
        &decode_file(reviewed, "1.5", "null", "1", "rgb24"),
        w as usize,
        h as usize,
        3,
        true,
    );
    let out = with_vision(&f, &export, &vision);
    assert_eq!(out["mattes"], json!([]), "{out}");
    let exported = f.path("prepared-export.mp4");
    assert_eq!(ffprobe(&exported)["format"]["duration"], "3.000000");
    check_colors(
        &decode_file(exported, "1.5", "null", "1", "rgb24"),
        320,
        180,
        3,
        true,
    );
    assert_eq!(f.source(), prepared);
    assert_eq!(
        fs::read_to_string(f.path("home/inferences")).unwrap(),
        "inference\n"
    );
}

#[test]
fn n8_docs_occlusion_bakes_an_ordinary_layer_with_a_detached_person_mask() {
    let f = Fixture::new();
    fs::copy(super::portrait_fixture(), f.path("person.png")).unwrap();
    let cli = f.command();
    passed(run(
        Command::new("ffmpeg")
            .current_dir(&f.dir.0)
            .envs(cli.get_envs().filter_map(|(k, v)| v.map(|v| (k, v))))
            .args([
                "-nostdin",
                "-v",
                "error",
                "-framerate",
                "2",
                "-loop",
                "1",
                "-i",
                "person.png",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:sample_rate=48000:duration=6",
                "-vf",
                "pad=420:180:100:0,crop=320:180:x='if(lt(t,3),100,0)':y=0",
                "-t",
                "6",
                "-threads",
                "1",
                "-pix_fmt",
                "yuv420p",
                "-c:v",
                "libx264",
                "-c:a",
                "aac",
                "plate.mp4",
            ]),
        None,
    ));
    timeline(&f, "");
    let guide = doc(&f, "behind-subject-compositing");
    let body = section(&guide, "Bake an ordinary layer");
    let [mask] = commands(body);
    let before = f.source();
    assert_eq!(mask.json(&f)["occlusion"], true);
    assert_eq!(
        f.source(),
        before,
        "a detached mask must not attach to the timeline"
    );
    let output = f.path("subject-mask.mkv");
    assert!(output.is_file());
    let frames = [("0.5", 0), ("4", 100), ("5.5", 100)];
    for (time, offset) in frames {
        let mask = decode_file(output.clone(), time, "null", "1", "gray");
        assert_eq!(mask.len(), 320 * 180);
        assert!(
            mask.iter().all(|&pixel| matches!(pixel, 0 | 255)),
            "occlusion mask must be binary at {time}"
        );
        assert_eq!(
            mask[super::PORTRAIT_FACE + offset],
            255,
            "the matte must follow the face at {time}"
        );
        assert_eq!(
            mask[super::PORTRAIT_FACE + (100 - offset)],
            0,
            "the other face position must stay clear at {time}"
        );
        assert_eq!(
            mask[super::PORTRAIT_BACKGROUND + offset],
            0,
            "the matte removes the background at {time}"
        );
    }
    let mut png = png::Encoder::new(fs::File::create(f.path("title.png")).unwrap(), 320, 180);
    png.set_color(png::ColorType::Rgba);
    let mut png = png.write_header().unwrap();
    let pixels: Vec<u8> = (0..180)
        .flat_map(|y| {
            let alpha = if (70..110).contains(&y) { 255 } else { 0 };
            [0, 255, 0, alpha].repeat(320)
        })
        .collect();
    png.write_image_data(&pixels).unwrap();
    png.finish().unwrap();
    let bake = body
        .split("```sh\n")
        .nth(2)
        .unwrap()
        .split("\n```")
        .next()
        .unwrap();
    assert!(bake.starts_with("ffmpeg -nostdin "), "{bake}");
    passed(run(
        Command::new("/bin/bash")
            .current_dir(&f.dir.0)
            .envs(cli.get_envs().filter_map(|(k, v)| v.map(|v| (k, v))))
            .args(["-euo", "pipefail", "-c", bake]),
        None,
    ));
    let file = f.path("with-title.mp4");
    let probe = ffprobe(&file);
    assert_eq!(probe["format"]["duration"], "6.000000");
    assert_eq!(probe["streams"][1]["codec_type"], "audio");
    let source_audio = amplitude(&read_pcm(&f.path("plate.mp4")), 440., 1., 5.);
    let baked_audio = amplitude(&read_pcm(&file), 440., 1., 5.);
    assert!(
        source_audio > 0.10 && (0.9..1.1).contains(&(baked_audio / source_audio)),
        "bake lost or changed the source audio: {source_audio} -> {baked_audio}"
    );
    for (time, offset) in frames {
        let before = decode_file(f.path("plate.mp4"), time, "null", "1", "rgb24");
        let after = decode_file(file.clone(), time, "null", "1", "rgb24");
        let (before, _) = before.as_chunks::<3>();
        let (after, _) = after.as_chunks::<3>();
        for (point, reason) in [
            (super::PORTRAIT_FACE + offset, "the title stays behind the face"),
            (
                30 * 320 + 10,
                "the background outside the title stays intact",
            ),
        ] {
            assert!(
                before[point]
                    .into_iter()
                    .zip(after[point])
                    .all(|(a, b)| a.abs_diff(b) <= 12),
                "{reason} at {time}: {:?} -> {:?}",
                before[point],
                after[point]
            );
        }
        let [r, g, b] = after[super::PORTRAIT_BACKGROUND + offset];
        assert!(
            r < 35 && g > 215 && b < 35,
            "the title stays visible beside the person at {time}: {r},{g},{b}"
        );
    }
    assert_eq!(f.source(), before);
}

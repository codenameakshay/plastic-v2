use super::*;

const SWATCHES: [[u8; 3]; 8] = [
    [0; 3],
    [64; 3],
    [128; 3],
    [192; 3],
    [255; 3],
    [55, 156, 55],
    [188, 120, 52],
    [35, 64, 118],
];

pub(super) fn swatches(f: &Fixture, file: &str, colors: &[[u8; 3]]) {
    let line: Vec<_> = (0..160)
        .flat_map(|x| colors[x * colors.len() / 160])
        .collect();
    let mut encoder = png::Encoder::new(File::create(f.path(file)).unwrap(), 160, 90);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&line.repeat(90))
        .unwrap();
}

fn sample(f: &Fixture, review: &Value, count: usize) -> Vec<[[u8; 3]; 8]> {
    assert_eq!(review["frames"].as_array().unwrap().len(), count);
    (0..count)
        .map(|i| {
            assert_eq!(review["frames"][i]["at"], i as f64 + 0.5);
            let (w, h, pixels) = frame_pixels(f, review, i);
            assert_eq!((w, h), (160, 90));
            let ungraded = &review["frames"][i]["before"];
            let original = png_pixels(&fs::read(f.path(ungraded.as_str().unwrap())).unwrap()).2;
            let row = |rgba: &[u8]| {
                std::array::from_fn(|s| {
                    let p = (45 * 160 + 10 + s * 20) * 4;
                    rgba[p..p + 3].try_into().unwrap()
                })
            };
            assert_eq!(
                row(&original),
                SWATCHES,
                "comparison source changed at frame {i}"
            );
            row(&pixels)
        })
        .collect()
}

fn cast([red, _, blue]: [u8; 3]) -> i16 {
    i16::from(red) - i16::from(blue)
}

fn chroma(rgb: [u8; 3]) -> u8 {
    rgb.into_iter().max().unwrap() - rgb.into_iter().min().unwrap()
}

#[test]
fn doc_color_prints_the_owned_lut_and_replays_after_relocation() {
    let f = Fixture::new();
    let body = doc(&f, "color-grading");
    let guide = section(&body, "Apply a LUT from a file");
    let [check, apply, inspect] = commands(guide);
    let [print, check_moved, reapply, look_moved] =
        commands(section(&body, "Move an edit with its LUT"));
    f.write(
        "lut.tsx",
        &super::super::code_example(guide, "lut.tsx").unwrap(),
    );
    let cube = format!("LUT_3D_SIZE 2\n{}", "0 0 0\n".repeat(8));
    f.write("look.cube", &cube);
    solid_png(&f, "shot.png", [40, 80, 160]);
    let plan = check.json(&f);
    let owned = plan["would_import_luts"][0]["path"].as_str().unwrap();
    assert!(owned.starts_with("luts/") && owned.ends_with(".cube"));
    assert!(!f.project.join("luts").exists());
    assert_eq!(apply.json(&f)["imported_luts"], plan["would_import_luts"]);
    assert_eq!(fs::read_to_string(f.project.join(owned)).unwrap(), cube);
    let original = inspect.json(&f);

    print.redirect(&f);
    let source = fs::read_to_string(f.path("timeline.tsx")).unwrap();
    let tsx = plastic_core::tsx::parse(&source).unwrap();
    let props = &tsx.root.children[0].children[1].props;
    assert_eq!(
        props["colorGrade"]["lut"],
        json!({"file":owned,"intensity":0.5,"stage":"look"})
    );
    assert!(
        props
            .get("plastic")
            .and_then(|p| p.pointer("/look/color/lut"))
            .is_none()
    );
    assert!(!source.contains("./look.cube"));
    let moved = f.path("moved.plastic");
    fs::rename(&f.project, &moved).unwrap();
    fs::rename(f.path("look.cube"), f.path("offline.cube")).unwrap();
    let full = source.replace(r#""intensity":0.5"#, r#""intensity":1"#);
    assert_ne!(full, source, "did not edit the printed LUT");
    f.write("timeline.tsx", &full);
    assert_fields(
        &check_moved.json(&f),
        &json!({"/ok":true,"/would_import_luts":{"len":0}}),
    );
    assert_fields(
        &reapply.json(&f),
        &json!({"/applied":true,"/imported_luts":{"len":0}}),
    );
    let relocated = look_moved.json(&f);
    assert_eq!(
        frame_pixels(&f, &original, 0),
        frame_pixels(&f, &relocated, 0)
    );
    let (_, _, graded) = frame_pixels(&f, &relocated, 1);
    assert!(
        graded
            .as_chunks::<4>()
            .0
            .iter()
            .all(|px| *px == [0, 0, 0, 255])
    );
}

#[test]
fn doc_color_keeps_a_valid_lut_when_graphics_reject_the_edit() {
    let f = Fixture::new();
    let body = doc(&f, "color-grading");
    let guide = section(&body, "Apply a LUT from a file");
    let [check, apply, _look] = commands(guide);
    let source = super::super::code_example(guide, "lut.tsx").unwrap();
    let rejected = source.replace(
        "</track>",
        r#"<code id="bad" start={0} end={1} codeComposition={{width:160,height:90,source:"export default function Graphic(_input) { return <div>{Date.now()}</div>; }"}} /></track>"#,
    );
    solid_png(&f, "shot.png", [40, 80, 160]);
    f.write(
        "look.cube",
        &format!("LUT_3D_SIZE 2\n{}", "0 0 0\n".repeat(8)),
    );
    f.write("lut.tsx", &rejected);
    let saved = f.source();
    let history = f.json(&["history", "$project"]);
    let out = check.output(&f, str::to_owned);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let plan = parse_json(&String::from_utf8(out.stdout).unwrap());
    assert_fields(
        &plan,
        &json!({"/ok":false,"/would_import_luts":{"len":1},"/graphics":{"len":1}}),
    );
    let path = plan["would_import_luts"][0]["path"].as_str().unwrap();
    assert!(!f.project.join(path).exists());
    let out = apply.output(&f, str::to_owned);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("[blocked-global]"),
        "{out:?}"
    );
    assert!(String::from_utf8_lossy(&out.stderr).contains(&format!("imported LUT: look.cube ({path})")));
    assert_eq!(fs::read(f.project.join(path)).unwrap(), fs::read(f.path("look.cube")).unwrap());
    assert!(f.tsx().contains(path));
    assert!(f.tsx().contains("blocked-global"));
    assert_eq!(f.source(), saved);
    assert_eq!(f.json(&["history", "$project"]), history);
}

#[test]
fn doc_color_compares_skin_and_highlights_at_the_same_time() {
    let f = Fixture::new();
    fs::copy(portrait_fixture(), f.path("portrait.png")).unwrap();
    let source = r#"<timeline aspect="16:9"><track id="shot">
        <image id="portrait" src="./portrait.png" start={0} end={2} GRADE/>
        </track></timeline>"#;
    f.write("base.tsx", &source.replace("GRADE", ""));
    f.json(&["source", "apply", "$project", "base.tsx"]);
    let before = f.json(&[
        "look", "$project", "--at", "0.5,1,1.5", "--stats", "--width", "320", "--out", "before",
    ]);
    f.write("graded.tsx", &source.replace("GRADE", "colorGrade={{saturation:0.5}}"));
    assert_eq!(f.json(&["source", "apply", "$project", "graded.tsx"])["applied"], true);
    let after = f.json(&[
        "look", "$project", "--at", "0.5,1,1.5", "--stats", "--compare", "--width", "320",
        "--out", "after", "--sheet", "grade.png",
    ]);
    assert_eq!(after["frames"].as_array().unwrap().len(), 3);
    assert_eq!(after["sheet"], "grade.png");
    let (sheet_width, sheet_height, sheet) = png_pixels(&fs::read(f.path("grade.png")).unwrap());
    let tile_width = sheet_width as usize / 2;
    let row_height = sheet_height as usize / 3;
    let sheet_channels = sheet.len() / (sheet_width as usize * sheet_height as usize);
    assert!(matches!(sheet_channels, 3 | 4));
    let pixel = |rgba: &[u8], x: usize, y: usize| -> [u8; 3] {
        rgba[(y * 320 + x) * 4..][..3].try_into().unwrap()
    };
    for (i, time) in [0.5, 1.0, 1.5].into_iter().enumerate() {
        let row = &after["frames"][i];
        assert_eq!(row["at"], time);
        assert_eq!(before["frames"][i]["at"], time);
        assert_eq!(row["before_stats"], before["frames"][i]["stats"]);
        let saturation = |stats: &Value| stats["saturation"]["mean"].as_f64().unwrap();
        assert!(saturation(&row["stats"]) < saturation(&row["before_stats"]));

        let comparison = fs::read(f.path(row["before"].as_str().unwrap())).unwrap();
        let (w, h, original) = frame_pixels(&f, &before, i);
        let (bw, bh, ungraded) = png_pixels(&comparison);
        assert_eq!((bw, bh, ungraded.as_slice()), (w, h, original.as_slice()));
        let (ww, hh, graded) = frame_pixels(&f, &after, i);
        assert_eq!((w, h, ww, hh), (320, 180, 320, 180));
        let skin = pixel(&original, 119, 112);
        let softer_skin = pixel(&graded, 119, 112);
        assert!(skin[0] > skin[2] + 20, "invalid face sample: {skin:?}");
        assert!(softer_skin[0] > softer_skin[2] && chroma(softer_skin) < chroma(skin), "{skin:?} -> {softer_skin:?}");
        let sheet_skin = |column: usize| -> [u8; 3] {
            let x = column * tile_width + 119 * tile_width / 320;
            let y = i * row_height + 112 * tile_width / 320;
            let offset = (y * sheet_width as usize + x) * sheet_channels;
            sheet[offset..offset + 3].try_into().unwrap()
        };
        assert!(chroma(sheet_skin(0)) > chroma(sheet_skin(1)), "sheet row {i} must show before on the left");
        let white = pixel(&original, 223, 44);
        let graded_white = pixel(&graded, 223, 44);
        assert!(white.into_iter().all(|channel| channel > 120), "invalid highlight sample: {white:?}");
        assert!(white.into_iter().zip(graded_white).all(|(a, b)| a.abs_diff(b) <= 20), "{white:?} -> {graded_white:?}");
    }
}

#[test]
fn doc_color_reads_wheels_tone_and_keyed_curves_saturation_and_lut_order() {
    let f = Fixture::new();
    let body = doc(&f, "color-grading");
    let guide = section(&body, "Read the grading fields");
    let [check, apply, look] = commands(guide);
    f.write(
        "fields.tsx",
        &super::super::code_example(guide, "fields.tsx").unwrap(),
    );
    swatches(&f, "swatches.png", &SWATCHES);
    f.write(
        "invert.cube",
        "LUT_3D_SIZE 2\n1 1 1\n0 1 1\n1 0 1\n0 0 1\n1 1 0\n0 1 0\n1 0 0\n0 0 0\n",
    );
    let revision = f.source()["revision"].clone();
    let checked = check.json(&f);
    assert_eq!(checked["ok"], true);
    assert_eq!(f.source()["revision"], revision);
    assert_eq!(apply.json(&f)["applied"], true);
    let review = look.json(&f);
    let frames = sample(&f, &review, 14);
    let [
        base,
        wheel,
        curve,
        key,
        mono,
        input,
        look,
        hue,
        hue_luma,
        luma_sat,
        offset,
        lift,
        gamma,
        red_green,
    ] = frames.as_slice()
    else {
        unreachable!()
    };
    assert_eq!(*base, SWATCHES);
    assert!(
        cast(wheel[2]) > 20 && wheel[2][1] == base[2][1],
        "gain wheel: {:?}",
        wheel[2]
    );
    assert!(
        curve[0][0] > 15 && curve[4][0] < 235,
        "master curve: {curve:?}"
    );
    assert!(
        curve[2][2] > curve[2][0] + 15,
        "blue channel curve: {curve:?}"
    );
    assert!(
        chroma(key[5]) < chroma(base[5]) / 2,
        "keyed green: {:?}",
        key[5]
    );
    assert!(
        key[6].iter().zip(base[6]).all(|(&a, b)| a.abs_diff(b) <= 2),
        "orange shifted"
    );
    assert!(
        mono.iter().all(|&rgb| chroma(rgb) <= 1),
        "monochrome: {mono:?}"
    );
    assert!(
        cast(input[2]) > 20 && cast(look[2]) < -20,
        "LUT stage: {input:?} / {look:?}"
    );
    assert!(
        hue[5][2] > base[5][2] + 30 && hue[5][0].abs_diff(base[5][0]) <= 2,
        "green hue: {hue:?}"
    );
    assert!(
        hue_luma[5][1] > base[5][1] + 20,
        "green luminance: {hue_luma:?}"
    );
    assert!(
        chroma(luma_sat[7]) < chroma(base[7]) / 2
            && chroma(luma_sat[6]).abs_diff(chroma(base[6])) <= 2,
        "dark saturation: {luma_sat:?}"
    );
    assert!(
        offset[1][0] > base[1][0] + 10 && offset[2][0] > base[2][0] + 10,
        "offset: {offset:?}"
    );
    assert!(
        lift[1][0] > base[1][0] + 10 && lift[4] == base[4] && lift[1][1] == base[1][1],
        "red shadows: {lift:?}"
    );
    assert!(
        gamma[2][1] > base[2][1] + 10 && gamma[0] == base[0] && gamma[4] == base[4],
        "green midtones: {gamma:?}"
    );
    assert!(
        red_green[2][0] > 150 && red_green[2][1] < 105 && red_green[2][2] == 128,
        "red and green channel curves: {red_green:?}"
    );
    assert_eq!(
        ffprobe(&f.path("field-review.png"))["streams"][0]["codec_name"],
        "png"
    );
}

#[test]
fn doc_color_recipes_change_the_expected_properties() {
    let f = Fixture::new();
    let body = doc(&f, "color-grading");
    let guide = section(&body, "Try a grading recipe");
    let [apply, look] = commands(guide);
    f.write(
        "recipes.tsx",
        &super::super::code_example(guide, "recipes.tsx").unwrap(),
    );
    swatches(&f, "swatches.png", &SWATCHES);
    assert_eq!(apply.json(&f)["applied"], true);
    let frames = sample(&f, &look.json(&f), 16);
    let [
        base,
        warm,
        cool,
        bright,
        dark,
        contrast,
        faded,
        moody,
        golden,
        teal,
        bleach,
        vivid,
        muted,
        mono,
        night,
        film,
    ] = frames.as_slice()
    else {
        unreachable!()
    };
    assert_eq!(*base, SWATCHES);
    assert!(cast(warm[2]) > 5, "warmer: {warm:?}");
    assert!(cast(cool[2]) < -5, "cooler: {cool:?}");
    assert!(bright[2][0] > 135, "brighter: {bright:?}");
    assert!(dark[2][0] < 121, "darker: {dark:?}");
    assert!(
        contrast[1][0] < 60 && contrast[3][0] > 200,
        "contrast: {contrast:?}"
    );
    assert!(faded[0][0] > 9 && faded[4][0] < 250, "faded: {faded:?}");
    assert!(moody[2][0] < 124 && cast(moody[1]) < -2, "moody: {moody:?}");
    assert!(cast(golden[2]) > cast(warm[2]) + 5, "golden: {golden:?}");
    assert!(
        teal[5][2] > base[5][2] + 10 && cast(teal[2]) > 0 && cast(teal[0]) < 0,
        "teal/orange: {teal:?}"
    );
    let orange = chroma(base[6]);
    assert!(
        chroma(bleach[6]) < orange - orange / 4,
        "bleach: {bleach:?}"
    );
    assert!(chroma(vivid[6]) > orange + 10, "vivid: {vivid:?}");
    assert!(chroma(muted[6]) < orange - 15, "muted: {muted:?}");
    assert!(
        mono.iter().all(|&color| chroma(color) <= 1),
        "monochrome: {mono:?}"
    );
    assert!(
        night[2][0] < 85 && cast(night[2]) < -5,
        "day for night: {night:?}"
    );
    assert!(film[0][0] > 5 && film[4][0] < 250, "film LUT: {film:?}");
    assert_eq!(
        ffprobe(&f.path("recipe-review.png"))["streams"][0]["codec_name"],
        "png"
    );
}

#[test]
fn doc_color_manually_corrects_a_cast_without_changing_the_next_shot() {
    let f = Fixture::new();
    let body = doc(&f, "color-grading");
    let guide = section(&body, "Correct a cool cast on one shot");
    let [apply, before, update, after] = commands(guide);
    let source = super::super::code_example(guide, "cast.tsx").unwrap();
    let grade = super::super::code_example(guide, "cast-grade.tsx").unwrap();
    swatches(
        &f,
        "underwater.png",
        &[[31, 40, 48], [90, 130, 142], [177, 201, 211]],
    );
    swatches(&f, "shore.png", &[[16; 3], [128; 3], [216; 3]]);
    f.write("cast.tsx", &source);
    assert_eq!(apply.json(&f)["applied"], true);
    let initial = before.json(&f);
    f.write(
        "cast.tsx",
        &source.replace("end={2} />", &format!("end={{2}} {} />", grade.trim())),
    );
    assert_eq!(update.json(&f)["applied"], true);
    let corrected = after.json(&f);
    assert_eq!(corrected["frames"].as_array().unwrap().len(), 3);
    for i in 0..3 {
        let original = &initial["frames"][i]["stats"];
        let reviewed = &corrected["frames"][i]["stats"];
        assert_eq!(&corrected["frames"][i]["before_stats"], original);
        assert_eq!(corrected["frames"][i]["at"], i as f64 + 0.5);
        if i < 2 {
            let original_temp = original["cast"]["mids"]["temp"].as_f64().unwrap();
            let new_temp = reviewed["cast"]["mids"]["temp"].as_f64().unwrap();
            assert!(
                original_temp < -0.15 && new_temp < 0.0 && new_temp > original_temp + 0.05,
                "cool cast must decrease: {original_temp} to {new_temp}"
            );
            assert!(reviewed["blacks"].as_f64().unwrap() < original["blacks"].as_f64().unwrap());
            let (_, _, before_pixels) = frame_pixels(&f, &initial, i);
            let (_, _, after_pixels) = frame_pixels(&f, &corrected, i);
            let point = |pixels: &[u8], x: usize| -> [u8; 3] {
                let byte = (45 * 160 + x) * 4;
                pixels[byte..byte + 3].try_into().unwrap()
            };
            let old_cast = cast(point(&before_pixels, 80));
            let new_cast = cast(point(&after_pixels, 80));
            assert!(
                old_cast < new_cast && new_cast < 0,
                "midtone pixels: {old_cast} to {new_cast}"
            );
            let dark = |pixels: &[u8]| point(pixels, 20).into_iter().map(u16::from).sum::<u16>();
            assert!(dark(&after_pixels) < dark(&before_pixels));
        } else {
            assert_eq!(
                frame_pixels(&f, &corrected, i),
                frame_pixels(&f, &initial, i)
            );
        }
    }
    assert_eq!(
        ffprobe(&f.path("cast-review.png"))["streams"][0]["codec_name"],
        "png"
    );
}

#[test]
fn doc_source_matches_an_adjustment_to_video_and_a_shot_to_a_graded_timeline_frame() {
    let f = Fixture::new();
    let body = doc(&f, "source");
    let guide = section(&body, "Match a video or a graded timeline frame");
    let [check, apply, print, look] = commands(guide);
    let source = super::super::code_example(guide, "matches.tsx").unwrap();
    f.write("matches.tsx", &source);
    solid_png(&f, "shot.png", [80, 110, 135]);
    passed(run(
        Command::new("ffmpeg")
            .args([
                "-nostdin",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=0x2346aa:s=160x90:r=12:d=2,drawbox=color=0x647278:t=fill:enable='gte(t,1.25)'",
                "-c:v",
                "libx264",
                "-threads",
                "1",
            ])
            .arg(f.path("ref.mp4")),
        None,
    ));
    let previous = f.source();
    let history = f.json(&["history", "$project"]);
    let plan = check.json(&f);
    assert_eq!(plan["ok"], true, "{plan}");
    let matches = plan["matched"].as_array().unwrap();
    assert_eq!(matches.len(), 2, "{plan}");
    for item in ["section-grade", "second"] {
        let fit = matches.iter().find(|row| row["item"] == item).unwrap();
        assert!(
            fit["distance_after"].as_f64().unwrap() < fit["distance_before"].as_f64().unwrap(),
            "{fit}"
        );
    }
    assert_eq!(f.source(), previous);
    assert_eq!(f.json(&["history", "$project"]), history);
    let saved = apply.json(&f);
    assert_eq!(saved["applied"], true);
    assert_eq!(saved["matched"], plan["matched"]);
    print.redirect(&f);
    let printed = fs::read_to_string(f.path("timeline.tsx")).unwrap();
    assert!(
        !printed.contains("ref.mp4") && !printed.contains("match:"),
        "{printed}"
    );
    let timeline = plastic_core::tsx::parse(&printed).unwrap();
    let grade = |track: usize, item: usize| &timeline.root.children[track].children[item].props["colorGrade"];
    for fitted in [grade(0, 0), grade(1, 1)] {
        assert!(
            fitted["wheels"].is_object() && fitted["curves"].is_object(),
            "{fitted}"
        );
    }
    assert!(
        !f.source()["project"]["media"]
            .as_object()
            .unwrap()
            .values()
            .any(|m| {
                ["path", "name"]
                    .into_iter()
                    .any(|key| m[key].as_str().is_some_and(|s| s.ends_with("ref.mp4")))
            })
    );
    let review = look.json(&f);
    let center = |pixels: &[u8]| -> [u8; 3] {
        let p = (45 * 160 + 80) * 4;
        pixels[p..p + 3].try_into().unwrap()
    };
    let frames: Vec<_> = (0..3)
        .map(|i| {
            let (w, h, rgba) = frame_pixels(&f, &review, i);
            assert_eq!((w, h), (160, 90));
            let path = review["frames"][i]["before"].as_str().unwrap();
            assert_eq!(
                center(&png_pixels(&fs::read(f.path(path)).unwrap()).2),
                [80, 110, 135]
            );
            center(&rgba)
        })
        .collect();
    let distance = |a: [u8; 3], b: [u8; 3]| -> u32 {
        a.into_iter()
            .zip(b)
            .map(|(a, b)| u32::from(a.abs_diff(b)))
            .sum()
    };
    let late = [100, 114, 120];
    let early = [35, 70, 170];
    assert!(distance(frames[0], late) < 25, "{frames:?}");
    assert!(distance(frames[0], late) < distance(frames[0], [80, 110, 135]));
    assert!(distance(frames[0], late) < distance(frames[0], early));
    assert!(
        distance(frames[1], frames[2]) < distance([80, 110, 135], frames[2]) / 2,
        "{frames:?}"
    );

    let reference_only = source.replacen("</track>", r#"<adjustment id="reference-only" start={2} end={3} colorGrade={{saturation:0}} /></track>"#, 1);
    f.write("matches.tsx", &reference_only);
    let saved_source = f.source();
    let saved_history = f.json(&["history", "$project"]);
    let reference_only_plan = check.json(&f);
    assert_eq!(reference_only_plan["ok"], true);
    assert_eq!(f.source(), saved_source);
    assert_eq!(f.json(&["history", "$project"]), saved_history);
    assert!(
        reference_only_plan["ops"]
            .as_array()
            .unwrap()
            .iter()
            .any(|op| op == "addItem reference-only")
    );
    let fitted_shot = |report: &Value| {
        report["matched"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["item"] == "second")
            .unwrap()
            .clone()
    };
    let fit = fitted_shot(&reference_only_plan);
    assert!(
        fit["distance_before"].as_f64().unwrap()
            > fitted_shot(&plan)["distance_before"].as_f64().unwrap(),
        "the reference-only adjustment should change the measured reference: {fit}"
    );
    let applied = apply.json(&f);
    assert_eq!(applied["applied"], true);
    assert_eq!(applied["matched"], reference_only_plan["matched"]);
    let review = look.json(&f);
    let fitted = center(&frame_pixels(&f, &review, 1).2);
    let reference = center(&frame_pixels(&f, &review, 2).2);
    assert!(chroma(reference) <= 1, "reference should be monochrome: {reference:?}");
    assert!(
        distance(fitted, reference) < distance(frames[1], reference) / 2,
        "fitted {fitted:?} should match monochrome {reference:?} better than {:?}",
        frames[1]
    );
}

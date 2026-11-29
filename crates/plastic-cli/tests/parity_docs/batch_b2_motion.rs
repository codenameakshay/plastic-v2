use super::*;

fn unexpected_horizontal_rule(frame: &[[u8; 4]], plate: &[[u8; 4]]) -> Option<(usize, usize)> {
    for y in 0..90 {
        let mut run = 0;
        for x in 0..160 {
            let baseline = (66..=120).contains(&x) && (75..=76).contains(&y);
            let i = y * 160 + x;
            if !baseline && frame[i][0].abs_diff(plate[i][0]) > 30 {
                run += 1;
                if run == 15 {
                    return Some((x + 1 - run, y));
                }
            } else {
                run = 0;
            }
        }
    }
    None
}

#[test]
fn doc_motion_chart_uses_two_headlines_one_footage_accent_and_a_data_baseline() {
    let mut f = Fixture::new();
    f.project = f.path("chart.plastic");
    f.json(&["project", "create", "Chart", "--out", "$project"]);
    let guide = doc(&f, "motion-graphics");
    let section = section(
        &guide,
        "Use headlines, a shared accent, and a data baseline",
    );
    let [apply, check, place, look] = commands(section);
    let chart = super::super::code_example(section, "count.tsx").unwrap();
    f.write("count.tsx", &chart);
    let edit = super::super::code_example(section, "chart-edit.tsx").unwrap();
    f.write("chart-edit.tsx", &edit);
    let background = [31, 43, 52];
    let teal = [141, 226, 192];
    let mut shot = background.repeat(160 * 90);
    for row in shot.as_chunks_mut::<{ 160 * 3 }>().0.iter_mut().skip(80) {
        row[..12 * 3].copy_from_slice(&teal.repeat(12));
    }
    let mut encoder = png::Encoder::new(File::create(f.path("chart-shot.png")).unwrap(), 160, 90);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&shot)
        .unwrap();
    f.write(
        "footage.tsx",
        r#"<timeline><track id="picture"><image src="./chart-shot.png" start={0} end={2} /></track></timeline>"#,
    );
    f.json(&["source", "apply", "$project", "footage.tsx"]);
    let clean = f.json(&[
        "look",
        "$project",
        "--at",
        "0.5",
        "--width",
        "160",
        "--out",
        "clean-plate",
    ]);
    let (w, h, original) = frame_pixels(&f, &clean, 0);
    assert_eq!((w, h), (160, 90));

    assert_eq!(apply.json(&f)["applied"], true);
    let saved = f.source();
    let titles = saved["project"]["tracks"][0]["items"].as_array().unwrap();
    assert_eq!(titles.len(), 2, "do not add a breadcrumb or label track");
    for (i, headline) in ["Start here", "Now it grows"].into_iter().enumerate() {
        assert_fields(
            &titles[i],
            &json!({
                "/text": headline, "/style/font_family": "Manrope", "/style/font_weight": 500,
                "/start": {"seconds": i}, "/end": {"seconds": i + 1},
            }),
        );
    }
    let checked = check.json(&f);
    assert_eq!(checked["ok"], true);
    assert_eq!(checked["findings"], json!([]));
    let checked_frames = checked["frames"].as_array().unwrap();
    assert_eq!(checked_frames.len(), 6);
    assert!(checked_frames.iter().all(|row| row["painted"] == true));
    let placed = place.json(&f);
    let saved = f.source();
    let tracks = saved["project"]["tracks"].as_array().unwrap();
    assert_eq!(
        tracks
            .iter()
            .map(|t| t["id"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["headlines", "graphics", "picture"]
    );
    assert_fields(
        &tracks[1]["items"][0],
        &json!({
            "/id": placed["item"], "/type": "code", "/start": {"seconds": 0}, "/end": {"seconds": 2}
        }),
    );
    let media = placed["media"].as_str().unwrap();
    let saved_chart = saved["project"]["media"][media]["source"].as_str().unwrap();
    assert!(saved_chart.contains(r#"fontFamily:"Inter, sans-serif",fontWeight:500"#));
    let review = look.json(&f);
    assert_eq!(review["frames"].as_array().unwrap().len(), 5);
    assert_eq!(
        ffprobe(&f.path("count-edit.png"))["streams"][0]["codec_name"],
        "png"
    );
    let mut headline_frames = Vec::new();
    for (i, at) in [0.5, 0.75, 1.0, 1.25, 1.5].into_iter().enumerate() {
        assert_eq!(review["frames"][i]["at"], at);
        let (w, h, pixels) = frame_pixels(&f, &review, i);
        assert_eq!((w, h), (160, 90));
        let rgba = pixels.as_chunks::<4>().0;
        let pixel = |x: usize, y: usize| rgba[160 * y + x];
        assert_eq!(pixel(6, 85)[..3], teal);
        assert_eq!(
            pixel(80, 72),
            pixel(6, 85),
            "use the footage accent at {at}s"
        );
        let upper_bar = pixel(80, 57)[0];
        assert!(
            if i < 2 {
                upper_bar < 45
            } else {
                upper_bar > 120
            },
            "bar growth at {at}s: {upper_bar}"
        );
        assert!(
            (90..120).all(|x| pixel(x, 76)[..3] != background),
            "zero line at {at}s"
        );
        assert!(
            (26..57).any(|x| (63..74).any(|y| pixel(x, y)[..3] != background)),
            "chart label missing at {at}s"
        );
        let headline = &rgba[160 * 7..160 * 38];
        assert!(headline.iter().filter(|p| p[..3] != background).count() > 40);
        headline_frames.push(headline.to_vec());
        let clean = original.as_chunks::<4>().0;
        assert_eq!(
            unexpected_horizontal_rule(rgba, clean),
            None,
            "decorative rule at {at}s"
        );
        if i == 0 {
            let mut underlined = rgba.to_vec();
            underlined[160 * 34 + 55..160 * 34 + 105].fill([249, 249, 245, 255]);
            assert_eq!(
                unexpected_horizontal_rule(&underlined, clean),
                Some((55, 34))
            );
        }
        for (n, (after, before)) in rgba.iter().zip(clean).enumerate() {
            let (x, y) = (n % 160, n / 160);
            if ((35..125).contains(&x) && (7..38).contains(&y))
                || ((24..123).contains(&x) && (47..79).contains(&y))
            {
                continue;
            }
            assert_eq!(after, before, "unexpected decoration at ({x},{y}) at {at}s");
        }
    }
    assert_eq!(headline_frames[0], headline_frames[1]);
    assert_ne!(
        headline_frames[1], headline_frames[2],
        "headline did not change at the cut"
    );
    assert_eq!(headline_frames[2], headline_frames[3]);
    assert_eq!(headline_frames[3], headline_frames[4]);

    f.write(
        "chart-edit.tsx",
        &edit.replace(r#"fontFamily="Manrope""#, r#"fontFamily="Inter""#),
    );
    assert_eq!(apply.json(&f)["applied"], true);
    let fallback = f.json(&[
        "look",
        "$project",
        "--at",
        "0.5",
        "--width",
        "160",
        "--out",
        "inter-control",
    ]);
    let (w, h, inter) = frame_pixels(&f, &fallback, 0);
    assert_eq!((w, h), (160, 90));
    assert_ne!(
        headline_frames[0],
        inter.as_chunks::<4>().0[160 * 7..160 * 38],
        "Manrope fell back to Inter"
    );
}

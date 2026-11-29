use super::*;

#[test]
fn doc_code_rejects_each_documented_lint_class_without_saving() {
    let f = Fixture::new();
    let body = doc(&f, "code");
    let guide = section(&body, "Read lint findings");
    let [check, source_check, apply] = commands(guide);
    let saved = f.source();
    let history = f.json(&["history", "$project"]);
    let mut cases = BTreeMap::new();
    for line in guide
        .lines()
        .filter(|line| line.starts_with("| ") && line.contains('`'))
    {
        let (_, rest) = line.split_once("| ").unwrap();
        let (rule, _) = rest.split_once(" | ").unwrap();
        let source = line.split('`').nth(1).unwrap();
        assert!(
            cases.insert(rule, source).is_none(),
            "duplicate case {rule}"
        );
    }
    assert_eq!(cases.len(), 21);
    for (rule, source) in &cases {
        f.write("rejected.tsx", source);
        let out = check.output(&f, str::to_owned);
        assert_eq!(out.status.code(), Some(1), "{rule}: {out:?}");
        let report = parse_json(&String::from_utf8(out.stdout).unwrap());
        assert_eq!(report["ok"], false, "{rule}: {report}");
        assert!(
            report["findings"]
                .as_array()
                .unwrap()
                .iter()
                .any(|finding| {
                    let finding = finding.as_str().unwrap();
                    finding.starts_with(&format!("[{rule}] "))
                        && finding.rsplit_once(" (1:").is_some_and(|(_, col)| {
                            col.strip_suffix(')')
                                .and_then(|n| n.parse::<usize>().ok())
                                .is_some_and(|col| (1..=source.len() + 1).contains(&col))
                        })
                }),
            "missing rule or source position for {rule}: {report}"
        );
    }
    f.write(
        "rejected.tsx",
        "export default function Graphic({time}) { return <div>{time}</div>; }",
    );
    assert_fields(
        &check.json(&f),
        &json!({"/ok":true,"/findings":[],"/compiled":true}),
    );

    let source = cases["blocked-global"];
    let composition = json!({"width":160,"height":90,"source":source});
    f.write(
        "rejected-edit.tsx",
        &format!(r#"<timeline><track id="graphics"><code id="bug" start={{0}} end={{1}} codeComposition={{{composition}}} /></track></timeline>"#),
    );
    let marker = "[blocked-global]";
    let out = source_check.output(&f, str::to_owned);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let report = parse_json(&String::from_utf8(out.stdout).unwrap());
    assert_eq!(report["ok"], false);
    assert!(report["graphics"].to_string().contains(marker), "{report}");
    let out = apply.output(&f, str::to_owned);
    let error = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(error.contains(marker), "{error}");
    assert_eq!(f.source(), saved);
    assert_eq!(f.json(&["history", "$project"]), history);
}

#[test]
fn doc_code_places_the_person_over_the_graphic_after_preparing_mattes() {
    let mut f = Fixture::new();
    let body = doc(&f, "code");
    let guide = section(&body, "Put a graphic behind a person");
    let [apply, front, prepare, behind] = commands(guide);
    let source = super::super::code_example(guide, "behind.tsx").unwrap();
    f.write("behind.tsx", &source);
    passed(run(
        Command::new("ffmpeg")
            .args([
                "-nostdin",
                "-v",
                "error",
                "-framerate",
                "24",
                "-loop",
                "1",
                "-i",
            ])
            .arg(portrait_fixture())
            .args(["-t", "1", "-threads", "1", "-pix_fmt", "yuv420p"])
            .arg(f.path("interview.mp4")),
        None,
    ));
    f.project = f.path("occlusion.plastic");
    f.json(&["new", "interview.mp4", "--out", "$project"]);
    let clean = f.json(&[
        "look",
        "$project",
        "--at",
        "0.5",
        "--width",
        "320",
        "--out",
        "clean-plate",
    ]);
    let (w, h, original) = frame_pixels(&f, &clean, 0);
    assert_eq!((w, h), (320, 180));
    assert_eq!(apply.json(&f)["applied"], true);
    let foreground = front.json(&f);
    let (_, _, over) = frame_pixels(&f, &foreground, 0);
    prepare.json(&f);
    let occluded = behind.json(&f);
    let (w, h, under) = frame_pixels(&f, &occluded, 0);
    assert_eq!((w, h), (320, 180));
    let px = |pixels: &[u8], index| -> [u8; 4] { pixels[index * 4..][..4].try_into().unwrap() };
    let green = [0, 255, 0, 255];
    assert_eq!(px(&over, PORTRAIT_FACE), green, "front fallback");
    assert_eq!(px(&over, PORTRAIT_BACKGROUND), green, "front fallback");
    let matches = |a: [u8; 4], b: [u8; 4], tolerance: u8| {
        a.into_iter()
            .zip(b)
            .all(|(a, b)| a.abs_diff(b) <= tolerance)
    };
    let background = px(&under, PORTRAIT_BACKGROUND);
    assert!(
        matches(background, green, 2),
        "the band still draws outside the person: {background:?}"
    );
    let face = px(&under, PORTRAIT_FACE);
    let clean_face = px(&original, PORTRAIT_FACE);
    assert!(!matches(face, green, 2), "band visible across the face");
    assert!(matches(face, clean_face, 9), "{face:?} vs {clean_face:?}");
    let above = 20 * 320 + 150;
    assert_eq!(px(&under, above), px(&original, above), "transparent area");
}

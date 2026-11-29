use super::{Fixture, commands, doc, frame_pixels, section};
use serde_json::{Value, json};

#[test]
fn n2_scene_renders_custom_meshes_instances_texture_and_matched_swatches() {
    let f = Fixture::new();
    let body = doc(&f, "3d-scenes");
    let guide = section(&body, "Combine custom geometry, instances, and color");
    f.write(
        "blocks.tsx",
        &super::super::code_example(guide, "blocks.tsx").unwrap(),
    );
    let [check] = commands(guide);
    let report = check.json(&f);
    assert_eq!(report["findings"], json!([]), "{report}");
    assert_eq!(report["frames"].as_array().unwrap().len(), 6);
    let (w, h, pixels) = frame_pixels(&f, &report, 0);
    assert_eq!((w, h), (320, 180));
    let point = |bytes: &[u8], x: usize, y: usize| -> [u8; 3] {
        bytes[(y * 320 + x) * 4..][..3].try_into().unwrap()
    };
    let first = |x, y| point(&pixels, x, y);
    let black = [0, 0, 0];
    assert_eq!(first(35, 48), [255, 255, 0], "lathe profile");
    assert_eq!(first(48, 48), black, "outside revolved profile");
    assert_eq!(first(79, 48), [0, 255, 255], "extruded triangle");
    assert_eq!(first(65, 39), black, "outside the top of the triangle");
    assert_eq!(first(122, 48), [255, 0, 255], "buffer triangle");
    assert_eq!(first(110, 38), black, "outside the buffer triangle");
    assert_eq!(first(232, 48), [255, 0, 0], "unscaled horizontal instance");
    assert_eq!(first(225, 58), black);
    assert_eq!(first(275, 62), [0, 255, 0], "scaled vertical instance");
    assert_eq!(first(288, 48), black);
    for (x, expected) in [
        (39, [128, 32, 0]),
        (63, [0, 128, 0]),
        (87, [128, 32, 0]),
        (111, [0, 128, 0]),
    ] {
        let actual = first(x, 126);
        assert!(
            actual.iter().zip(expected).all(|(a, b)| a.abs_diff(b) <= 2),
            "texture x={x}: {actual:?}"
        );
    }
    let (_, _, last) = frame_pixels(&f, &report, 5);
    assert_eq!(
        first(189, 48),
        [255, 255, 255],
        "horizontal arm at the first time"
    );
    assert_eq!(point(&last, 189, 48), black, "arm left the first position");
    assert_eq!(
        point(&last, 170, 31),
        [255, 255, 255],
        "the same arm pivots upward"
    );
    for frame in [&pixels, &last] {
        let custom = point(frame, 230, 126);
        let standard = point(frame, 268, 126);
        assert!(
            custom.iter().zip(standard).all(|(a, b)| a.abs_diff(b) <= 2),
            "{custom:?} != {standard:?}"
        );
        assert!(custom[2] > custom[1] && custom[1] > custom[0], "{custom:?}");
    }
    assert!(point(&last, 230, 126)[2] > first(230, 126)[2] + 5);
}

fn template<'a>(body: &'a str, heading: &str) -> &'a str {
    section(body, heading)
        .split_once("```tsx\n")
        .unwrap()
        .1
        .split_once("\n```")
        .unwrap()
        .0
}

fn check_template(f: &Fixture, body: &str, source: &str, out: &str) -> Value {
    let command = super::super::command_examples(body).pop().unwrap();
    let command = super::Example::parse(&command);
    f.write("scene.tsx", source);
    let mut args = command.args;
    let out_arg = args.iter().position(|arg| *arg == "--out").unwrap() + 1;
    args[out_arg] = out;
    let report = f.json(&args);
    assert_eq!(report["findings"], json!([]), "{report}");
    assert_eq!(report["painted"], 6, "{report}");
    report
}

#[test]
fn n2_studio_renders_the_environment_shadow_and_liquid_through_glass() {
    let f = Fixture::new();
    let body = doc(&f, "3d-scene-templates");
    let source = template(&body, "Studio product");
    let review = check_template(&f, &body, source, "studio");
    let (w, h, baseline) = frame_pixels(&f, &review, 0);
    assert_eq!((w, h), (320, 180));
    assert_ne!(baseline, frame_pixels(&f, &review, 5).2, "camera move");
    let variant = |remove, replace, out| {
        assert!(source.contains(remove));
        let edited = source.replace(remove, replace);
        frame_pixels(&f, &check_template(&f, &body, &edited, out), 0).2
    };
    let dim_environment = variant("? 6 : 0.04", "? 0.04 : 0.04", "dim-environment");
    let no_shadow = variant("spotLight castShadow", "spotLight", "no-shadow");
    let opaque = variant("transmission={0.96}", "transmission={0}", "opaque");
    let pixel = |frame: &[u8], x: usize, y: usize| -> [u8; 3] {
        frame[(y * 320 + x) * 4..][..3].try_into().unwrap()
    };
    let luma = |rgb: [u8; 3]| rgb.into_iter().map(i32::from).sum::<i32>();
    assert!(
        luma(pixel(&baseline, 171, 45)) > luma(pixel(&dim_environment, 171, 45)) + 120,
        "bright environment panel must appear on the cap"
    );
    let shadow = luma(pixel(&no_shadow, 194, 147)) - luma(pixel(&baseline, 194, 147));
    assert!(
        (15..=70).contains(&shadow),
        "the pedestal casts a floor shadow: {shadow}"
    );
    assert_eq!(
        pixel(&baseline, 163, 152),
        pixel(&no_shadow, 163, 152),
        "the lit floor stays lit"
    );
    let [r, g, b] = pixel(&baseline, 160, 80);
    assert!(
        r > g + 25 && g > b + 10,
        "orange liquid is visible through glass: {r},{g},{b}"
    );
    let [r, g, b] = pixel(&opaque, 160, 80);
    assert!(
        r < g && b < g,
        "opaque glass must hide the liquid: {r},{g},{b}"
    );
    let brighter_liquid = variant(
        "emissiveIntensity={0.34}",
        "emissiveIntensity={4}",
        "brighter-liquid",
    );
    assert!(
        pixel(&brighter_liquid, 160, 80)[0] > pixel(&baseline, 160, 80)[0] + 10,
        "raising emission must brighten the liquid through the glass"
    );
}

#[test]
fn n2_outdoor_template_distance_fog_changes_the_far_set() {
    let f = Fixture::new();
    let body = doc(&f, "3d-scene-templates");
    let source = template(&body, "Outdoor golden hour");
    let fog = r##"<fog attach="fog" args={["#e0b986", 9, 28]} />"##;
    assert!(source.contains(fog));
    let with = frame_pixels(&f, &check_template(&f, &body, source, "fog"), 0).2;
    let without = frame_pixels(
        &f,
        &check_template(&f, &body, &source.replace(fog, ""), "no-fog"),
        0,
    )
    .2;
    let change = with
        .as_chunks::<4>()
        .0
        .iter()
        .zip(without.as_chunks::<4>().0)
        .filter(|(a, b)| a[..3].iter().zip(&b[..3]).any(|(a, b)| a.abs_diff(*b) > 24))
        .count();
    assert!(
        (100..320 * 90).contains(&change),
        "fog must change part of the scene: {change}"
    );
}

#[test]
fn n2_space_template_moves_from_night_into_day_and_draws_the_rim_and_moon() {
    let f = Fixture::new();
    let body = doc(&f, "3d-scene-templates");
    let source = template(&body, "Space");
    let full = check_template(&f, &body, source, "space");
    let stripped = source
        .replace(r#"name="Moon""#, r#"name="Moon" visible={false}"#)
        .replace(
            r#"name="Atmosphere""#,
            r#"name="Atmosphere" visible={false}"#,
        );
    let bare = check_template(&f, &body, &stripped, "planet-only");
    let night = frame_pixels(&f, &bare, 0).2;
    let day = frame_pixels(&f, &bare, 5).2;
    let center = |frame: &[u8]| {
        let mut swatches = Vec::new();
        for y in 73..=110 {
            for x in 143..=175 {
                swatches.push(<[u8; 3]>::try_from(&frame[(y * 320 + x) * 4..][..3]).unwrap());
            }
        }
        swatches
    };
    let night_center = center(&night);
    let day_center = center(&day);
    let brightness = |pixels: &[[u8; 3]]| {
        pixels
            .iter()
            .flatten()
            .copied()
            .map(usize::from)
            .sum::<usize>()
            / pixels.len()
    };
    assert!(
        brightness(&day_center) > brightness(&night_center) + 120,
        "the orbit must reach daylight"
    );
    let cities = night_center
        .iter()
        .filter(|[r, g, b]| {
            i16::from(*r) - i16::from(*g) > 15 && i16::from(*g) - i16::from(*b) > 10
        })
        .count();
    let oceans = day_center
        .iter()
        .filter(|[r, g, b]| i16::from(*b) - i16::from(*g) > 15 && g > r)
        .count();
    assert!(
        cities > 60 && oceans > 200,
        "{cities} night lights, {oceans} blue ocean pixels"
    );
    let halo = frame_pixels(&f, &full, 0).2;
    let ring = halo
        .as_chunks::<4>()
        .0
        .iter()
        .zip(night.as_chunks::<4>().0)
        .filter(|(a, b)| {
            i16::from(a[2]) - i16::from(b[2]) > 20 && i16::from(a[2]) - i16::from(a[0]) > 30
        })
        .count();
    assert!(ring > 500, "the shell must add a blue rim: {ring}");
    let late = frame_pixels(&f, &full, 5).2;
    let moon = late
        .as_chunks::<4>()
        .0
        .iter()
        .zip(day.as_chunks::<4>().0)
        .enumerate()
        .filter(|(i, (a, b))| i % 320 > 220 && *a != *b && a[..3] == [147, 138, 125])
        .count();
    assert!(
        moon > 100,
        "the moon must enter view beyond the planet: {moon}"
    );

    let variant = |needle: &str, replacement, out| {
        assert!(stripped.contains(needle), "missing scene input: {needle}");
        let source = stripped.replace(needle, replacement);
        frame_pixels(&f, &check_template(&f, &body, &source, out), 5).2
    };
    let changed = |a: &[u8], b: &[u8]| {
        a.as_chunks::<4>()
            .0
            .iter()
            .zip(b.as_chunks::<4>().0)
            .filter(|(a, b)| a[..3].iter().zip(&b[..3]).any(|(x, y)| x.abs_diff(*y) > 5))
            .count()
    };
    let no_clouds = variant("clouds*0.66", "clouds*0.", "no-clouds");
    assert!(changed(&day, &no_clouds) > 100, "clouds never color the planet");
    let no_ice = variant("vec3(0.67,0.8,1.),ice", "vec3(0.67,0.8,1.),ice*0.", "no-ice");
    assert!(changed(&day, &no_ice) > 100, "no visible ice caps");
    let no_stars = variant("<points>", "<points visible={false}>", "no-stars");
    assert!(changed(&day, &no_stars) > 30, "no visible starfield");
}

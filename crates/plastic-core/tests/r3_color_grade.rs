use plastic_core::{
    color::{self, Curves, GradeChain, Step},
    grade::match_editable,
    model::{Grade, Rgb},
};

fn chart(patches: &[[u8; 3]]) -> Vec<u8> {
    patches
        .iter()
        .flat_map(|&[r, g, b]| [r, g, b, 255].repeat(160))
        .collect()
}

fn fitted_patch_error(
    wheels: &Grade,
    curves: &Curves,
    source: &[[u8; 3]],
    reference: &[[u8; 3]],
) -> f32 {
    let n = 33;
    let lut = color::bake_steps(
        &[Step::Chain(GradeChain {
            wheels: Some(wheels),
            curves: Some(curves),
            lut: None,
        })],
        n,
    );
    let data: Vec<_> = lut
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&[r, g, b, _]| [r, g, b])
        .collect();
    source
        .iter()
        .zip(reference)
        .map(|(&a, &b)| {
            let fit = color::sample_lut(n, &data, a.map(|v| f32::from(v) / 255.0));
            fit.into_iter()
                .zip(b)
                .map(|(x, y)| (x - f32::from(y) / 255.0).abs())
                .sum::<f32>()
        })
        .sum()
}

#[test]
fn reference_fit_writes_keyed_curves_that_improve_shared_colors() {
    let source = [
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
    let (wheels, curves) = match_editable(&chart(&source), 160, 5, &chart(&reference), 1.0);
    assert!(!curves.hue_vs_sat.is_empty(), "{curves:?}");
    assert!(!curves.hue_vs_hue.is_empty(), "{curves:?}");
    assert!(
        color::keyed_curve(&curves.hue_vs_hue, 0.0, true) > 0.0,
        "red should move forward across the hue seam"
    );
    assert_eq!(
        color::keyed_curve(&curves.hue_vs_sat, 0.5, true),
        0.0,
        "unshared cyan stays anchored"
    );
    let mut global = curves.clone();
    global.hue_vs_sat.clear();
    global.hue_vs_hue.clear();
    let before = fitted_patch_error(&wheels, &global, &source, &reference);
    let after = fitted_patch_error(&wheels, &curves, &source, &reference);
    assert!(
        after < before * 0.95,
        "rendered patch error {before} -> {after}"
    );
    let (_, off) = match_editable(&chart(&source), 160, 5, &chart(&reference), 0.0);
    assert!(off.hue_vs_sat.is_empty() && off.hue_vs_hue.is_empty());

    for (strength, expected) in [(-4.0, 0.0), (4.0, 1.0)] {
        let fitted = match_editable(&chart(&source), 160, 5, &chart(&reference), strength);
        let bounded = match_editable(&chart(&source), 160, 5, &chart(&reference), expected);
        assert_eq!(fitted, bounded, "strength {strength}");
    }
}

#[test]
fn reference_fit_to_gray_keeps_only_tone_and_desaturation() {
    let source = chart(&[[164, 112, 98], [201, 154, 116], [90; 3], [109, 158, 193]]);
    for reference in [
        [[117; 3], [156; 3], [90; 3], [148; 3]],
        [
            [117, 118, 119],
            [158, 156, 157],
            [90, 88, 89],
            [149, 150, 148],
        ],
    ] {
        let (wheels, curves) = match_editable(&source, 160, 4, &chart(&reference), 1.0);
        assert_eq!(wheels.saturation, 0.0);
        assert_eq!(
            [wheels.offset, wheels.lift, wheels.gamma, wheels.gain],
            [Rgb::default(); 4]
        );
        assert!(curves.hue_vs_sat.is_empty() && curves.hue_vs_hue.is_empty());
        let rgb = color::curves(&curves, [0.64, 0.44, 0.38], wheels.saturation);
        assert_eq!(rgb, [rgb[0]; 3]);
        let error = (rgb[0] - 117.0 / 255.0).abs();
        assert!(error < 0.1, "{rgb:?}");
    }
}

#[test]
fn keyed_hue_curves_wrap_and_clamp_without_tinting_neutrals() {
    let curve = Curves {
        hue_vs_sat: vec![[-0.1, 3.0], [0.5, -4.0], [1.1, 9.0]],
        hue_vs_hue: vec![[-0.1, 2.0], [0.3, -5.0], [0.7, 0.5]],
        ..Curves::default()
    };
    let clipped = Curves {
        hue_vs_sat: vec![[0.0, 1.0], [0.5, -1.0]],
        hue_vs_hue: vec![[0.0, 1.0], [0.3, -1.0], [0.7, 0.5]],
        ..Curves::default()
    };
    let apply = |rgb| color::curves(&curve, rgb, 1.0);
    let compare = |x: [f32; 3], y: [f32; 3]| {
        x.into_iter()
            .zip(y)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max)
    };
    for input in [[0.8, 0.15, 0.15], [0.4, 0.8, 0.1], [0.12, 0.4, 0.7]] {
        let output = apply(input);
        assert_eq!(output, color::curves(&clipped, input, 1.0));
        assert!(output.iter().all(|c| (0.0..=1.0).contains(c)), "{output:?}");
    }
    assert!(compare(apply([0.8, 0.1501, 0.15]), apply([0.8, 0.15, 0.1501])) < 0.001);
    assert_eq!(apply([0.5; 3]), [0.5; 3]);
    assert!(compare(apply([0.5001, 0.5, 0.5]), [0.5; 3]) < 0.0003);
    assert!(compare(apply([0.5, 0.5001, 0.5]), [0.5; 3]) < 0.0003);
}

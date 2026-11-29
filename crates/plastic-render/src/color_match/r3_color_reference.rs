use super::*;
use plastic_core::{model::Canvas, tsx};
use std::fs;

fn chart() -> (crate::export::TemporaryPath, Project) {
    let path =
        crate::export::unique_sibling(&std::env::temp_dir().join("plastic-r3-color"), "reference");
    fs::create_dir(&path).unwrap();
    let scratch = crate::export::TemporaryPath {
        path,
        directory: true,
    };
    let mut ppm = b"P6\n32 32\n255\n".to_vec();
    for i in 0..32 * 32 {
        ppm.extend([40 + (2 * (i % 32)) as u8; 3]);
    }
    fs::write(scratch.path.join("chart.ppm"), ppm).unwrap();
    let base = Project {
        id: "r3".into(),
        name: "Timeline match".into(),
        canvas: Canvas {
            width: 32,
            height: 32,
            fps: 10,
            sample_rate: 48000,
        },
        media: Default::default(),
        tracks: Vec::new(),
        provenance: None,
        markers: Vec::new(),
    };
    (scratch, base)
}

#[test]
fn timeline_match_keeps_grades_unique_to_the_reference() {
    let (scratch, base) = chart();
    let dir = &scratch.path;
    let source = r#"<timeline>
  <track id="upper" kind="adjustment">
    <adjustment id="reference-only" start={0} end={1} colorGrade={{ wheels: { gain: { y: 0.65 } } }} />
  </track>
  <track id="hidden" kind="adjustment" visible={false}>
    <adjustment id="hidden-track" start={0} end={1} colorGrade={{ wheels: { gain: { y: 1 } } }} />
  </track>
  <track id="disabled" kind="adjustment">
    <adjustment id="hidden-item" hidden={true} start={0} end={1} colorGrade={{ wheels: { gain: { y: 1 } } }} />
  </track>
  <track id="look" kind="adjustment">
    <adjustment id="shared" start={0} end={2} colorGrade={{ wheels: { gain: { y: 0.45 } } }} />
  </track>
  <track id="lower-look" kind="adjustment">
    <adjustment id="also-shared" start={0} end={2} colorGrade={{ wheels: { gain: { y: 0.15 } } }} />
  </track>
  <track id="pictures" kind="video">
    <image id="reference" src="./chart.ppm" start={0} end={1} />
    <image id="target" src="./chart.ppm" start={1} end={2} />
  </track>
</timeline>"#;
    let before = tsx::apply(None, &base, source, dir, true).unwrap().project;
    let script = source.replace(
        "end={2} />",
        "end={2} colorGrade={{ match: { frame: 0.5 } }} />",
    );
    let result =
        tsx::apply_with_grade_match(None, &before, &script, dir, true, |project, id, request| {
            resolve(project, dir, id, request)
        })
        .unwrap();
    assert_eq!(result.matched.len(), 1, "{:?}", result.diagnostics);
    let mut frames = Frames::new(Arc::new(result.project), dir, 32, 32).unwrap();
    let reference = measure(frames.render(5).unwrap(), 32, 32);
    let after = measure(frames.render(15).unwrap(), 32, 32);
    let mut frames = Frames::new(Arc::new(before), dir, 32, 32).unwrap();
    let bare = measure(frames.render(15).unwrap(), 32, 32);
    let delta = distance(&bare, &reference);
    let residual = distance(&after, &reference);
    assert!(
        delta > 0.25 && residual < delta * 0.25,
        "rendered distance {delta} -> {residual}"
    );
}

#[test]
fn timeline_match_excludes_partial_overlap_but_not_an_adjacent_grade() {
    let (scratch, base) = chart();
    let dir = &scratch.path;
    let source = r#"<timeline>
  <track id="shared" kind="adjustment">
    <adjustment id="overlap" start={0} end={1.1} colorGrade={{ wheels: { gain: { y: 0.8 } } }} />
  </track>
  <track id="pictures" kind="video">
    <image id="reference" src="./chart.ppm" start={0} end={1} />
    <image id="target" src="./chart.ppm" start={1} end={2} colorGrade={{ match: { frame: 0.5 } }} />
  </track>
</timeline>"#;
    let check = |source: &str| {
        let applied =
            tsx::apply_with_grade_match(None, &base, source, dir, true, |p, id, request| {
                resolve(p, dir, id, request)
            })
            .unwrap();
        assert_eq!(applied.matched.len(), 1);
        let fit = &applied.matched[0];
        (fit.distance_before, fit.distance_after)
    };
    let shared = check(source);
    let adjacent = check(&source.replace("end={1.1}", "end={1}"));
    assert_eq!(shared.0, 0.0);
    assert!(
        adjacent.0 > 0.25 && adjacent.1 < adjacent.0 * 0.25,
        "{adjacent:?}"
    );
}

#[test]
fn timeline_match_samples_no_grade_at_an_adjustments_end() {
    let (scratch, base) = chart();
    let dir = &scratch.path;
    let source = r#"<timeline>
  <track id="upper" kind="adjustment">
    <adjustment id="expired" start={0} end={0.5} colorGrade={{ wheels: { gain: { y: 0.8 } } }} />
  </track>
  <track id="pictures" kind="video">
    <image id="reference" src="./chart.ppm" start={0} end={1} />
    <image id="target" src="./chart.ppm" start={1} end={2} colorGrade={{ match: { frame: 0.5 } }} />
  </track>
</timeline>"#;
    let check = |source: &str| {
        let applied =
            tsx::apply_with_grade_match(None, &base, source, dir, true, |p, id, request| {
                resolve(p, dir, id, request)
            })
            .unwrap();
        assert_eq!(applied.matched.len(), 1);
        applied.matched[0].distance_before
    };
    assert!(check(&source.replace("frame: 0.5", "frame: 0.4")) > 0.25);
    assert_eq!(check(source), 0.0);
}

#[test]
fn timeline_self_reference_keeps_the_pictures_own_grade() {
    let (scratch, base) = chart();
    let dir = &scratch.path;
    let source = r#"<timeline>
  <track id="pictures" kind="video">
    <image id="target" src="./chart.ppm" start={0} end={1}
      colorGrade={{ wheels: { gain: { y: 0.8 } }, match: { frame: 0.5 } }} />
  </track>
</timeline>"#;
    let applied = tsx::apply_with_grade_match(None, &base, source, dir, true, |p, id, request| {
        resolve(p, dir, id, request)
    })
    .unwrap();
    let fit = &applied.matched[0];
    assert_eq!(fit.distance_before, 0.0);
    assert!(fit.distance_after < 0.08, "{fit:?}");
}

use plastic_core::time::Time;
use plastic_core::{model::*, tsx};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    sync::{
        LazyLock,
        atomic::{AtomicUsize, Ordering},
    },
};

const CONTRACTS: &str = include_str!("../../../parity/contracts/tsx.toml");
const LEDGER: &str = include_str!("../../../parity/obligations/tsx.json");

type Row = BTreeMap<&'static str, Value>;

// The table uses one quoted TOML key per obligation and JSON-compatible TOML
// strings and numbers. Keep this subset so the test needs no new dependency.
static ROWS: LazyLock<BTreeMap<&str, Row>> = LazyLock::new(|| {
    let mut rows = BTreeMap::new();
    let mut row: Option<&mut Row> = None;
    for line in CONTRACTS.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(id) = line.strip_prefix("[\"").and_then(|s| s.strip_suffix("\"]")) {
            assert!(!rows.contains_key(id), "duplicate contract {id}");
            row = Some(rows.entry(id).or_insert_with(BTreeMap::new));
        } else {
            let (key, value) = line.split_once(" = ").expect(line);
            assert!(
                row.as_deref_mut()
                    .expect(line)
                    .insert(key, serde_json::from_str(value).expect(line))
                    .is_none(),
                "duplicate field: {line}"
            );
        }
    }
    // These source cases still use the pre-implementation fixtures in the shared table.
    let segment_id = rows.get_mut("tsx.caption.captionSegments.id").unwrap();
    segment_id.insert("source", Value::from("retained"));
    segment_id.remove("unproven");
    let track_metadata = rows.get_mut("tsx.track.unknownAttributes").unwrap();
    track_metadata.insert("source", Value::from("retained"));
    track_metadata.insert("inert", Value::Bool(true));
    track_metadata.remove("reason");
    track_metadata.remove("unproven");
    for (id, attr) in [
        ("tsx.clip.backgroundRemoval", "backgroundRemoval"),
        ("tsx.image.backgroundRemoval", "backgroundRemoval"),
        ("tsx.clip.subjectOcclusion", "subjectOcclusion"),
    ] {
        let row = rows.get_mut(id).unwrap();
        let snippet = row["snippet"].as_str().unwrap().replace(
            &format!("{attr}={{true}}"),
            &format!(r#"{attr}={{{{"enabled":true,"status":"ready"}}}}"#),
        );
        row.insert("snippet", Value::from(snippet));
    }
    rows
});

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let target = std::env::temp_dir().join(format!(
            "plastic-tsx-contract-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&target).unwrap();
        Self(target)
    }

    fn files(&self, snippet: &str) {
        for (name, contents) in [
            (
                "grade.cube",
                "LUT_3D_SIZE 2\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n1 1 1\n1 1 1\n1 1 1\n1 1 1\n",
            ),
            (
                "graphic.tsx",
                "// size: 160 x 90\nexport default function Graphic(){return <div style={{color:__PROPS__.color ?? 'black'}}>Hello</div>}",
            ),
            (
                "effect.glsl",
                "void main(){fragColor=vec4(amount,0.0,0.0,1.0);}",
            ),
        ] {
            if snippet.contains(name) {
                fs::write(self.0.join(name), contents).unwrap();
            }
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn project() -> Project {
    let duration = Time::from_millis(4000);
    let mut media = BTreeMap::new();
    for (id, path, kind) in [
        (
            "still",
            "still.png",
            MediaKind::Image {
                width: 320,
                height: 180,
            },
        ),
        (
            "square",
            "square.png",
            MediaKind::Image {
                width: 180,
                height: 180,
            },
        ),
        (
            "banner",
            "banner.png",
            MediaKind::Image {
                width: 640,
                height: 180,
            },
        ),
        (
            "panorama",
            "panorama.mov",
            MediaKind::Video {
                width: 640,
                height: 180,
                duration,
                has_audio: false,
            },
        ),
        (
            "alt",
            "alt.png",
            MediaKind::Image {
                width: 320,
                height: 180,
            },
        ),
        (
            "film",
            "film.mov",
            MediaKind::Video {
                width: 320,
                height: 180,
                duration,
                has_audio: true,
            },
        ),
        (
            "portrait",
            "portrait.mov",
            MediaKind::Video {
                width: 180,
                height: 320,
                duration,
                has_audio: false,
            },
        ),
        ("tone", "tone.wav", MediaKind::Audio { duration }),
        ("other", "other.wav", MediaKind::Audio { duration }),
    ] {
        media.insert(
            id.to_string(),
            Media {
                name: id.into(),
                path: path.into(),
                kind,
            },
        );
    }
    Project {
        id: "contract".into(),
        name: "TSX contract".into(),
        canvas: Canvas {
            width: 320,
            height: 180,
            fps: 24,
            sample_rate: 48000,
        },
        tracks: vec![],
        provenance: None,
        markers: vec![],
        media,
    }
}

fn apply(base: &Project, source: &str, dir: &Path) -> anyhow::Result<tsx::Applied> {
    // This is the literal TSX candidate path used by `plastic source check`
    // and `plastic source apply`, before the CLI's media/graphics preflight.
    tsx::apply(None, base, source, dir, true)
}

#[test]
fn track_metadata_merges_by_attribute_and_keeps_unrelated_edits() {
    use serde_json::json;
    let fixture = Fixture::new();
    let base = apply(&project(), r#"<timeline><track id="lane" keep="before" drop="before" dispute="base" /></timeline>"#, &fixture.0)
        .unwrap().project;
    let mut current = base.clone();
    let lane = &mut current.tracks[0];
    lane.name = "Editor label".into();
    lane.unsupported.insert("editorOnly".into(), json!([true, 3]));
    lane.unsupported.insert("dispute".into(), json!("editor"));
    let file = r#"<timeline><track id="lane" keep="after" dispute="file" explicitNull={null} /></timeline>"#;
    let expected = |dispute: &str| BTreeMap::from([
        ("dispute".into(), json!(dispute)), ("keep".into(), json!("after")),
        ("explicitNull".into(), Value::Null), ("editorOnly".into(), json!([true, 3])),
    ]);
    for (prefer_file, dispute) in [(true, "file"), (false, "editor")] {
        let applied = tsx::apply(Some(&base), &current, file, &fixture.0, prefer_file).unwrap();
        assert_eq!(applied.conflicts, ["track lane"]);
        let lane = &applied.project.tracks[0];
        assert_eq!(lane.name, "Editor label");
        assert_eq!(lane.unsupported, expected(dispute));
    }
    let file = apply(&project(), file, &fixture.0).unwrap().project;
    let merged = plastic_core::merge::merge(&base, &current, &file);
    assert_eq!(merged.conflicts, ["track:lane"]);
    assert_eq!(merged.project.tracks[0].name, "Editor label");
    assert_eq!(merged.project.tracks[0].unsupported, expected("editor"));
}

fn contains_authored_value(printed: &Value, authored: &Value) -> bool {
    match (printed, authored) {
        (Value::Object(a), Value::Object(b)) => b.iter().all(|(key, value)| {
            key == "line"
                || a.get(key)
                    .is_some_and(|actual| contains_authored_value(actual, value))
        }),
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| contains_authored_value(a, b))
        }
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        (a, b) => a == b,
    }
}

fn retained_value(project: &Project, pointer: &str, expected: &Value) -> Result<(), String> {
    let printed = tsx::print(project, "parity");
    let tree = serde_json::to_value(tsx::parse(&printed).unwrap().root).unwrap();
    let actual = tree.pointer(pointer);
    if actual.is_some_and(|found| contains_authored_value(found, expected)) {
        Ok(())
    } else {
        Err(format!("expected {pointer} = {expected}, got {actual:?}"))
    }
}

fn witness(id: &str) {
    let row = &ROWS[id];
    assert!(!row["expect"].as_str().unwrap().is_empty(), "{id}");
    let snippet = row["snippet"].as_str().unwrap();
    let pointer = row["select"].as_str().unwrap();
    let authored = serde_json::to_value(tsx::parse(snippet).expect(id).root).unwrap();
    let expected = authored
        .pointer(pointer)
        .unwrap_or_else(|| panic!("{id}: input has no {pointer}"));
    let fixture = Fixture::new();
    fixture.files(snippet);

    let first = apply(&project(), snippet, &fixture.0);
    let outcome = row["source"].as_str().unwrap();
    if let Err(ref err) = first {
        let reason = format!("{err:#}");
        assert!(
            matches!(outcome, "rejected" | "requires-resolver"),
            "{id}: {reason}"
        );
        assert!(
            reason.contains(row["reason"].as_str().unwrap()),
            "{id}: {reason}"
        );
        return;
    }
    assert!(!matches!(outcome, "rejected" | "requires-resolver"));
    let first = first.unwrap();
    assert!(first.conflicts.is_empty(), "{id}: {:?}", first.conflicts);
    assert!(
        first.project.problems().is_empty(),
        "{id}: {:?}",
        first.project.problems()
    );
    if row.get("inert") == Some(&Value::Bool(true)) {
        assert_eq!(
            first.project.unsupported_count(),
            0,
            "{id}: this source metadata must not block delivery",
        );
    }
    if let Some(control) = row.get("plan_control").and_then(Value::as_str) {
        let shows_subject = |project: &Project| {
            plastic_core::plan::plan_at(project, Time::from_millis(500))
                .iter()
                .any(|layer| layer.item.id == "subject")
        };
        let control = apply(&project(), control, &fixture.0).expect(id);
        assert!(!shows_subject(&first.project), "{id}: authored overlay must be hidden without a matte");
        assert!(shows_subject(&control.project), "{id}: removing the attribute must reveal the overlay");
    }
    if let Some(model) = row.get("model").and_then(Value::as_str) {
        let project = serde_json::to_value(&first.project).unwrap();
        assert_eq!(project.pointer(model), row.get("equals"), "{id}: {model}");
    }
    if id == "tsx.track.locked" {
        let mut locked = first.project.clone();
        let remove = plastic_core::ops::Op::Delete {
            item: "child".into(),
        };
        let error = plastic_core::ops::apply(&mut locked, &remove)
            .unwrap_err()
            .to_string();
        assert!(error.contains("is locked"), "{error}");
        assert_eq!(locked, first.project);
        locked.tracks[0].locked = false;
        plastic_core::ops::apply(&mut locked, &remove).unwrap();
        assert!(locked.tracks[0].items.is_empty());
    }
    let printed = tsx::print(&first.project, "parity");
    let second = apply(&first.project, &printed, &fixture.0).expect(id);
    let stable =
        first.project == second.project && printed == tsx::print(&second.project, "parity");
    let retained = retained_value(&first.project, pointer, expected);
    if outcome == "retained" {
        assert!(stable, "{id}: replay stability");
        retained.unwrap_or_else(|failure| panic!("{id}: {failure}"));
        assert!(
            first.diagnostics.iter().all(|d| d.severity != "error"),
            "{id}: {:?}",
            first.diagnostics
        );
    } else if outcome == "normalized" {
        assert!(stable, "{id}: replay stability");
        assert!(retained.is_err(), "{id}: value now survives the print");
    } else {
        panic!("{id}: unrecognized source observation {outcome}");
    }
}

#[test]
fn aspect_refits_generated_scale_keys_for_clips_and_images() {
    for (kind, media) in [("clip", "panorama"), ("image", "banner")] {
        let fixture = Fixture::new();
        let snippet = format!(r#"<timeline aspect="16:9">
          <track id="lane" kind="video"><{kind} id="subject" src="{media}" start={{0}} end={{3}} /></track>
          <track id="layouts" kind="layout"><adjustment id="split" start={{1}} end={{2}}
            adjustmentKind="layout" layoutPresetId="split-horizontal"
            layoutSlots={{[{{"slotIndex":0,"trackId":"lane"}}]}} /></track>
        </timeline>"#);
        let apply_source = |base: &Project, source: &str| apply(base, source, &fixture.0).unwrap().project;
        let scales = |p: &Project| {
            let look = match &p.tracks[0].items[0].content {
                Content::Video { look, .. } | Content::Image { look, .. } => look,
                _ => unreachable!(),
            };
            let values = look.keyframes.iter().filter(|k| k.property == KeyProp::Scale)
                .flat_map(|k| k.keyframes.iter().map(|key| key.value)).collect::<Vec<_>>();
            (look.transform.scale, values)
        };
        let base = apply_source(&project(), &snippet);
        assert_eq!(scales(&base), (2.0, vec![2.0, 2.0, 1.0, 1.0, 2.0]));
        let printed = tsx::print(&base, "parity");
        let portrait = printed.replace("aspect=\"16:9\"", "aspect=\"9:16\"");
        let full = 512.0 / 81.0;
        let refit = apply_source(&base, &portrait);
        assert_eq!(scales(&refit), (full, vec![full, full, 1.0, 1.0, full]));
        let stripped = portrait.replace("        autoReframe\n", "");
        assert_ne!(stripped, portrait);
        assert_eq!(scales(&apply_source(&base, &stripped)), scales(&base));

        let mut authored = base.clone();
        let (Content::Video { look, .. } | Content::Image { look, .. }) =
            &mut authored.tracks[0].items[0].content else { unreachable!() };
        look.keyframes[0].keyframes[0].value = 1.75;
        let edited = tsx::print(&authored, "parity").replace("aspect=\"16:9\"", "aspect=\"9:16\"");
        assert_eq!(scales(&apply_source(&authored, &edited)), scales(&authored));

        let mut narrow_source = project();
        match &mut narrow_source.media.get_mut(media).unwrap().kind {
            MediaKind::Video { width, .. } | MediaKind::Image { width, .. } => *width = 240,
            _ => unreachable!(),
        }
        let narrow_source = apply_source(&narrow_source, &snippet.replace("16:9", "9:16"));
        assert!(!scales(&narrow_source).1.is_empty());
        let wide = tsx::print(&narrow_source, "parity").replace("aspect=\"9:16\"", "aspect=\"16:9\"");
        assert_eq!(scales(&apply_source(&narrow_source, &wide)), (1.0, vec![]));
    }
}

fn stripping_source_metadata_fails_retention(id: &str, attribute: &str) {
    let row = &ROWS[id];
    let authored = row["snippet"].as_str().unwrap();
    let pointer = row["select"].as_str().unwrap();
    let tree = serde_json::to_value(tsx::parse(authored).unwrap().root).unwrap();
    let expected = tree.pointer(pointer).unwrap();
    let fixture = Fixture::new();
    fixture.files(authored);
    let stripped = authored.replacen(attribute, "", 1);
    assert_ne!(stripped, authored, "{id}: attribute to strip is missing");
    let candidate = apply(&project(), &stripped, &fixture.0).unwrap();
    let failure = retained_value(&candidate.project, pointer, expected).expect_err(id);
    eprintln!("{id}: {failure}");
}

#[test]
fn inert_image_occlusion_contract_detects_removed_setting() {
    stripping_source_metadata_fails_retention(
        "tsx.image.subjectOcclusion",
        r#" subjectOcclusion={{"enabled":true}}"#,
    );
}

#[test]
fn text_animation_contract_detects_removed_option() {
    stripping_source_metadata_fails_retention(
        "tsx.text.textAnimation.unknownAttributes",
        r#","editorMemo":"memo""#,
    );
}

#[test]
fn transition_contracts_detect_removed_metadata() {
    for (id, attribute) in [
        ("tsx.clip.transitionIn.type", r#","type":"fade""#),
        ("tsx.image.transitionOut.unknownAttributes", r#","editorMemo":"kept""#),
        ("tsx.caption.transitionIn", r#" transitionIn={{"presetId":"fade","duration":0.75}}"#),
    ] {
        witness(id);
        stripping_source_metadata_fails_retention(id, attribute);
    }
}

#[test]
fn transition_metadata_preserves_cut_boundaries() {
    use plastic_core::plan::plan_at;
    let fixture = Fixture::new();
    let source = r#"<timeline><track kind="video">
        <image id="a" src="still" start={0} end={1} transitionOut={{"type":"dissolve","duration":0.25}} />
        <image id="b" src="alt" start={1} end={2} transitionIn={{"presetId":"dissolve","duration":0.75}} />
    </track></timeline>"#;
    let parse = |snippet: &str| apply(&project(), snippet, &fixture.0).unwrap().project;
    let authored = parse(source);
    let starts = |p: &Project, ms| plan_at(p, Time::from_millis(ms)).iter()
        .map(|layer| (layer.item.id.clone(), layer.transition_start))
        .collect::<Vec<_>>();
    let a = ("a".to_string(), Time::ZERO);
    let b = ("b".to_string(), Time::from_millis(250));
    assert_eq!(starts(&authored, 249), std::slice::from_ref(&a));
    assert_eq!(starts(&authored, 250), [a.clone(), b.clone()]);
    assert_eq!(starts(&authored, 1000), [b]);
    let no_explicit = parse(&source.replace(r#","duration":0.75"#, ""));
    assert_eq!(starts(&no_explicit, 999), std::slice::from_ref(&a));
    assert_eq!(starts(&no_explicit, 1000), [("b".into(), Time::from_millis(1000))]);
    let isolated = parse(&source.replace(r#"<image id="b" src="alt" start={1} end={2} transitionIn={{"presetId":"dissolve","duration":0.75}} />"#, ""));
    assert_eq!(starts(&isolated, 999), [a]);
    assert!(starts(&isolated, 1000).is_empty());
}

#[test]
fn standalone_caption_is_visible_until_but_not_at_its_end() {
    let fixture = Fixture::new();
    let snippet = r#"<timeline><track kind="caption"><caption id="subject" start={0.5}
        end={1} captionText="A line" /></track></timeline>"#;
    let p = apply(&project(), snippet, &fixture.0).unwrap().project;
    let active = |ms| plastic_core::plan::plan_at(&p, Time::from_millis(ms))
        .iter().any(|layer| layer.item.id == "subject");
    assert!(!active(499));
    assert!(active(500));
    assert!(active(999));
    assert!(!active(1000));
}

#[test]
fn effect_mode_never_adds_a_color_adjustment() {
    use plastic_core::plan::{Source, plan_at};
    let fixture = Fixture::new();
    let snippet = r#"<timeline>
      <track kind="adjustment"><adjustment id="top" start={0} end={2}
        adjustmentKind="effect" colorGrading={{"exposure":50}}
        effects={[{"id":"topFx","type":"vignette","intensity":0.875}]} /></track>
      <track kind="adjustment"><adjustment id="lower" start={0} end={2}
        adjustmentKind="effect" effects={[{"id":"lowerFx","type":"vignette","intensity":0.5}]} /></track>
      <track kind="adjustment"><adjustment id="grade" start={0} end={2}
        colorGrading={{"temperature":25}} effects={[{"id":"ignored","type":"vignette","intensity":1}]} /></track>
      <track kind="video"><image id="subject" start={0} end={2} src="still" /></track>
    </timeline>"#;
    let parse = |source: &str| apply(&project(), source, &fixture.0).unwrap().project;
    let p = parse(snippet);
    assert_eq!(p.unsupported_count(), 0);
    let [picture, effect]: [_; 2] = plan_at(&p, Time::from_millis(500)).try_into().unwrap();
    let [grade] = picture.adjustments.as_slice() else { panic!("only the LUT adjustment grades the image") };
    assert_eq!(grade.sliders.as_ref().unwrap().temperature, 25.0);
    assert!(matches!(effect.source, Source::Effects(effects) if effects[0]["id"] == "topFx"));
    let empty = parse(&snippet.replace(r#" effects={[{"id":"topFx","type":"vignette","intensity":0.875}]}"#, ""));
    let [picture, effect]: [_; 2] = plan_at(&empty, Time::from_millis(500)).try_into().unwrap();
    assert_eq!(picture.adjustments.len(), 1);
    assert!(matches!(effect.source, Source::Effects(effects) if effects[0]["id"] == "lowerFx"));
}

#[test]
fn effect_contracts_detect_removed_metadata() {
    let id = "tsx.image.effects";
    witness(id);
    stripping_source_metadata_fails_retention(
        id,
        r#" effects={[{"id":"local-1","type":"vignette","intensity":0.875,"radius":0.25,"softness":0.5}]}"#,
    );
}

#[test]
fn caption_composition_contract_detects_removed_metadata() {
    let id = "tsx.image.captionComposition";
    witness(id);
    stripping_source_metadata_fails_retention(
        id,
        r#" captionComposition={{"mode":"behind-subject","fallback":"hide"}}"#,
    );
}

#[test]
fn inert_keyframe_contracts_detect_removed_tracks() {
    for id in [
        "tsx.adjustment.keyframeTracks",
        "tsx.audio.keyframeTracks",
        "tsx.caption.keyframeTracks",
        "tsx.shader.keyframeTracks",
    ] {
        witness(id);
        stripping_source_metadata_fails_retention(
            id,
            r#" keyframeTracks={[{"property":"opacity","keyframes":[{"time":0,"value":1},{"time":1,"value":0.25}],"easing":"ease-in-out"}]}"#,
        );
    }
}

#[test]
fn inert_appearance_contracts_detect_removed_values() {
    for (id, attribute) in [
        ("tsx.audio.blendMode", r#" blendMode="multiply""#),
        ("tsx.adjustment.borderRadius", " borderRadius={360}"),
        ("tsx.shader.opacity", " opacity={0.25}"),
        ("tsx.caption.gaussianBlur", " gaussianBlur={48}"),
        ("tsx.code.borderRadius", " borderRadius={360}"),
        ("tsx.text.gaussianBlur", " gaussianBlur={48}"),
    ] {
        witness(id);
        stripping_source_metadata_fails_retention(id, attribute);
    }
}

#[test]
fn inert_crop_contracts_detect_removed_values() {
    for id in ["tsx.adjustment.crop", "tsx.audio.crop", "tsx.shader.crop"] {
        witness(id);
        stripping_source_metadata_fails_retention(
            id,
            r#" crop={{"top":0,"right":0,"bottom":0,"left":50}}"#,
        );
    }
}

#[test]
fn inert_transform_contracts_detect_removed_values() {
    for id in ["tsx.adjustment.transform", "tsx.audio.transform", "tsx.shader.transform"] {
        witness(id);
        stripping_source_metadata_fails_retention(id, r#" transform={{"x":480,"y":0,"scale":1,"rotation":0}}"#);
    }
    let caption = "tsx.caption.transform.flipX";
    witness(caption);
    stripping_source_metadata_fails_retention(caption, r#","flipX":true"#);
}

#[test]
fn trim_contracts_detect_removed_bounds() {
    for (id, attr) in [
        ("tsx.adjustment.in", " in={1}"),
        ("tsx.audio.out", " out={1.5}"),
        ("tsx.caption.out", " out={1.5}"),
        ("tsx.code.out", " out={1.5}"),
        ("tsx.image.in", " in={1}"),
        ("tsx.shader.out", " out={1.5}"),
        ("tsx.text.in", " in={1}"),
    ] {
        witness(id);
        stripping_source_metadata_fails_retention(id, attr);
    }
}

#[test]
fn muted_clip_keeps_linked_audio_gain_for_unmute() {
    let snippet = r#"<timeline><track kind="video"><clip id="subject" start={0} end={2}
        src="film" audioSrc="other" volume={75} audioFadeIn={{"duration":0.25}}
        muted={true} /></track></timeline>"#;
    let fixture = Fixture::new();
    let applied = apply(&project(), snippet, &fixture.0).unwrap().project;
    assert!(plastic_core::plan::audio_segments(&applied).is_empty());
    let printed = tsx::print(&applied, "parity");
    let unmuted = printed.replace("        muted\n", "");
    assert_ne!(unmuted, printed);
    let edited = apply(&applied, &unmuted, &fixture.0).unwrap().project;
    let [segment]: [_; 1] = plastic_core::plan::audio_segments(&edited).try_into().unwrap();
    assert_eq!((segment.media.as_str(), segment.gain, segment.fade_in), ("other", 0.75, 12000));
}

#[test]
fn forward_trim_out_preserves_the_timeline_clock() {
    let with_out = |id: &str| {
        let source = ROWS[id]["snippet"].as_str().unwrap();
        let fixture = Fixture::new();
        fixture.files(source);
        apply(&project(), source, &fixture.0).expect(id).project
    };
    let audio = with_out("tsx.audio.out");
    let [segment]: [_; 1] = plastic_core::plan::audio_segments(&audio).try_into().unwrap();
    assert_eq!((segment.src_start, segment.dst_start, segment.dst_end), (0, 0, 96000));

    let code = with_out("tsx.code.out");
    let at = Time::from_millis(1750);
    let [layer]: [_; 1] = plastic_core::plan::plan_at(&code, at).try_into().unwrap();
    assert!(matches!(layer.source, plastic_core::plan::Source::Code { at: source, .. } if source == at));
}

#[test]
fn shader_control_contract_detects_removed_editor_metadata() {
    let id = "tsx.shader.shaderComposition.controls.label";
    witness(id);
    stripping_source_metadata_fails_retention(id, r#""label":"Red","#);
    let fixture = Fixture::new();
    let source = ROWS[id]["snippet"].as_str().unwrap();
    let applied = apply(&project(), source, &fixture.0).unwrap();
    let saved: Project = serde_json::from_value(serde_json::to_value(applied.project).unwrap()).unwrap();
    let Content::Shader(shader) = &saved.tracks[0].items[0].content else { panic!("expected shader") };
    let (_, controls) = shader.source_and_controls();
    assert_eq!(controls["strength"], ShaderControl {
        label: Some("Red".into()), min: Some(0.0), max: Some(1.0), step: Some(0.125),
        format: Some(ShaderFormat::Number), toggle: Some(false),
    });
}

#[test]
fn shader_template_contract_detects_removed_template() {
    let id = "tsx.shader.shaderComposition.template";
    witness(id);
    let fixture = Fixture::new();
    let source = ROWS[id]["snippet"].as_str().unwrap();
    fixture.files(source);
    let applied = apply(&project(), source, &fixture.0).unwrap();
    let Content::Shader(shader) = &applied.project.tracks[0].items[0].content else { panic!("expected shader") };
    assert_eq!(shader.source_and_controls().0, "void main(){fragColor=vec4(amount,0.0,0.0,1.0);}");
    assert_eq!(shader.params["amount"], [0.75]);
    let printed = tsx::print(&applied.project, "parity");
    let without_template_file = Fixture::new();
    let replayed = apply(&applied.project, &printed, &without_template_file.0).unwrap();
    assert_eq!(replayed.project, applied.project);

    let stripped = source.replacen(r#""template":"./effect.glsl","#, "", 1);
    assert_ne!(stripped, source);
    let failure = apply(&project(), &stripped, &fixture.0).unwrap_err();
    assert!(format!("{failure:#}").contains("needs source or template"), "{failure:#}");
}

#[test]
fn named_shader_controls_come_from_the_template() {
    let fixture = Fixture::new();
    let source = ROWS["tsx.shader.shaderComposition.template"]["snippet"].as_str().unwrap();
    fixture.files(source);
    fs::write(fixture.0.join("shaders.json"),
        r#"{"effect":{"params":{"amount":0.1},"controls":{"amount":{"label":"Template","step":0.125}}}}"#).unwrap();
    let overridden = source.replace(r#""params":{"amount":0.75}"#,
        r#""params":{"amount":0.75},"controls":{"amount":{"label":"Override"}}"#);
    assert_ne!(overridden, source);
    let first = apply(&project(), &overridden, &fixture.0).unwrap();
    assert!(first.diagnostics.iter().any(|d| d.message.contains("supplies source and controls")));
    let Content::Shader(shader) = &first.project.tracks[0].items[0].content else { panic!("expected shader") };
    assert_eq!(shader.params["amount"], [0.75]);
    let (_, controls) = shader.source_and_controls();
    assert_eq!(controls["amount"].label.as_deref(), Some("Template"));
    let printed = tsx::print(&first.project, "parity");
    assert!(!printed.contains(r#""controls":"#));
    let fallback = Fixture::new();
    assert_eq!(apply(&first.project, &printed, &fallback.0).unwrap().project, first.project);
}

#[test]
fn code_template_contract_expands_props_and_detects_removed_template() {
    let snippet = ROWS["tsx.code.codeComposition.template"]["snippet"].as_str().unwrap();
    let fixture = Fixture::new();
    fixture.files(snippet);
    let applied = apply(&project(), snippet, &fixture.0).unwrap();
    let code = |p: &Project| {
        let Content::Code { media, .. } = &p.tracks[0].items[0].content else { unreachable!() };
        let MediaKind::Code { source, width, height, .. } = &p.media[media].kind else { unreachable!() };
        (source.clone(), *width, *height)
    };
    let (source, width, height) = code(&applied.project);
    assert_eq!((width, height), (160, 90));
    assert!(source.contains(r#"{"color":"red"}.color"#));
    assert!(!source.contains("__PROPS__"));
    assert_eq!(applied.project.unsupported_count(), 0);
    let without_props = snippet.replace(r#","props":{"color":"red"}"#, "");
    let stripped = apply(&project(), &without_props, &fixture.0).unwrap();
    assert!(code(&stripped.project).0.contains("{}.color"));
    assert_ne!(code(&stripped.project).0, source);

    let without_template = snippet.replace(r#""template":"./graphic.tsx","#, "");
    let error = apply(&project(), &without_template, &fixture.0).unwrap_err();
    assert!(format!("{error:#}").contains("needs source or template"));
    let no_file = Fixture::new();
    let printed = tsx::print(&applied.project, "parity");
    let replayed = apply(&applied.project, &printed, &no_file.0).unwrap();
    assert_eq!(replayed.project, applied.project);
    let stale_props = printed.replace(r#""color":"red""#, r#""color":"blue""#);
    assert!(apply(&applied.project, &stale_props, &no_file.0).is_err());
}

#[test]
fn shader_default_contract_detects_removed_reset_value() {
    let id = "tsx.shader.shaderComposition.defaults";
    witness(id);
    stripping_source_metadata_fails_retention(id, r#","defaults":{"strength":0.25}"#);
    let fixture = Fixture::new();
    let source = ROWS[id]["snippet"].as_str().unwrap();
    let applied = apply(&project(), source, &fixture.0).unwrap();
    let Content::Shader(shader) = &applied.project.tracks[0].items[0].content else { panic!("expected shader") };
    assert_eq!(shader.params["strength"], [0.875]);
}

macro_rules! cases {
    ($($test:ident => $id:literal,)*) => {
        $(#[test] fn $test() { witness($id); })*

        #[test]
        fn contract_index_covers_ledger() {
            let ledger: Value = serde_json::from_str(LEDGER).unwrap();
            let from_ledger: BTreeSet<_> = ledger.as_array().unwrap().iter()
                .map(|row| row["id"].as_str().unwrap()).collect();
            let from_contracts: BTreeSet<_> = ROWS.keys().copied().collect();
            let named_tests = [$(($id, stringify!($test)),)*];
            assert_eq!(from_ledger, from_contracts);
            assert_eq!(from_contracts, named_tests.iter().map(|&(id, _)| id).collect());
            assert_eq!(from_contracts.len(), named_tests.len());
            for (id, test) in named_tests {
                let sanitized = id.replace(|c: char| !c.is_ascii_alphanumeric(), "_");
                assert_eq!(test, sanitized.to_ascii_lowercase());
            }
        }
    };
}

#[test]
fn verified_contracts_require_retained_values_and_order_evidence() {
    let ledger: Vec<Value> = serde_json::from_str(LEDGER).unwrap();
    for row in ledger.iter().filter(|row| row["status"] == "verified") {
        let id = row["id"].as_str().unwrap();
        let contract = &ROWS[id];
        if contract["source"] == "normalized" {
            // The CLI owns file LUTs. Core alone can only embed their samples.
            let kind = match id {
                "tsx.adjustment.colorGrade.lut.file" => "adjustment",
                "tsx.clip.colorGrade.lut.file" => "clip",
                "tsx.image.colorGrade.lut.file" => "image",
                _ => panic!("{id} loses the authored value"),
            };
            let witness = format!("cargo:plastic-cli::parity_tsx_render::owned_lut_round_trips_{kind}");
            assert!(
                row["verifiers"].as_array().unwrap().iter().any(|verifier| {
                    verifier["kind"] == "golden" && verifier["id"] == witness
                }),
                "{id} has no project-owned LUT round-trip and pixel witness"
            );
        }
        if matches!(id, "tsx.timeline.children" | "tsx.track.children") {
            assert!(
                contract.contains_key("control")
                    && row["verifiers"].as_array().unwrap().iter().any(|verifier| {
                        verifier["id"]
                            .as_str()
                            .unwrap()
                            .starts_with("cargo:plastic-cli::parity_tsx_render::")
                    }),
                "{id} has no render comparison for compositing order"
            );
        }
    }
}

// One exact libtest name per obligation so the ledger can run independent receipts.
cases! {
    tsx_adjustment => "tsx.adjustment",
    tsx_adjustment_adjustmentkind => "tsx.adjustment.adjustmentKind",
    tsx_adjustment_blendmode => "tsx.adjustment.blendMode",
    tsx_adjustment_borderradius => "tsx.adjustment.borderRadius",
    tsx_adjustment_captioncomposition => "tsx.adjustment.captionComposition",
    tsx_adjustment_captioncomposition_fallback => "tsx.adjustment.captionComposition.fallback",
    tsx_adjustment_captioncomposition_mode => "tsx.adjustment.captionComposition.mode",
    tsx_adjustment_colorgrade => "tsx.adjustment.colorGrade",
    tsx_adjustment_colorgrade_curves => "tsx.adjustment.colorGrade.curves",
    tsx_adjustment_colorgrade_curves_blue => "tsx.adjustment.colorGrade.curves.blue",
    tsx_adjustment_colorgrade_curves_green => "tsx.adjustment.colorGrade.curves.green",
    tsx_adjustment_colorgrade_curves_huevshue => "tsx.adjustment.colorGrade.curves.hueVsHue",
    tsx_adjustment_colorgrade_curves_huevslum => "tsx.adjustment.colorGrade.curves.hueVsLum",
    tsx_adjustment_colorgrade_curves_huevssat => "tsx.adjustment.colorGrade.curves.hueVsSat",
    tsx_adjustment_colorgrade_curves_lumvssat => "tsx.adjustment.colorGrade.curves.lumVsSat",
    tsx_adjustment_colorgrade_curves_master => "tsx.adjustment.colorGrade.curves.master",
    tsx_adjustment_colorgrade_curves_red => "tsx.adjustment.colorGrade.curves.red",
    tsx_adjustment_colorgrade_lut => "tsx.adjustment.colorGrade.lut",
    tsx_adjustment_colorgrade_lut_file => "tsx.adjustment.colorGrade.lut.file",
    tsx_adjustment_colorgrade_lut_intensity => "tsx.adjustment.colorGrade.lut.intensity",
    tsx_adjustment_colorgrade_lut_preset => "tsx.adjustment.colorGrade.lut.preset",
    tsx_adjustment_colorgrade_lut_stage => "tsx.adjustment.colorGrade.lut.stage",
    tsx_adjustment_colorgrade_match => "tsx.adjustment.colorGrade.match",
    tsx_adjustment_colorgrade_match_at => "tsx.adjustment.colorGrade.match.at",
    tsx_adjustment_colorgrade_match_frame => "tsx.adjustment.colorGrade.match.frame",
    tsx_adjustment_colorgrade_match_reference => "tsx.adjustment.colorGrade.match.reference",
    tsx_adjustment_colorgrade_match_strength => "tsx.adjustment.colorGrade.match.strength",
    tsx_adjustment_colorgrade_saturation => "tsx.adjustment.colorGrade.saturation",
    tsx_adjustment_colorgrade_wheels => "tsx.adjustment.colorGrade.wheels",
    tsx_adjustment_colorgrade_wheels_gain => "tsx.adjustment.colorGrade.wheels.gain",
    tsx_adjustment_colorgrade_wheels_gain_b => "tsx.adjustment.colorGrade.wheels.gain.b",
    tsx_adjustment_colorgrade_wheels_gain_g => "tsx.adjustment.colorGrade.wheels.gain.g",
    tsx_adjustment_colorgrade_wheels_gain_r => "tsx.adjustment.colorGrade.wheels.gain.r",
    tsx_adjustment_colorgrade_wheels_gain_y => "tsx.adjustment.colorGrade.wheels.gain.y",
    tsx_adjustment_colorgrade_wheels_gamma => "tsx.adjustment.colorGrade.wheels.gamma",
    tsx_adjustment_colorgrade_wheels_gamma_b => "tsx.adjustment.colorGrade.wheels.gamma.b",
    tsx_adjustment_colorgrade_wheels_gamma_g => "tsx.adjustment.colorGrade.wheels.gamma.g",
    tsx_adjustment_colorgrade_wheels_gamma_r => "tsx.adjustment.colorGrade.wheels.gamma.r",
    tsx_adjustment_colorgrade_wheels_gamma_y => "tsx.adjustment.colorGrade.wheels.gamma.y",
    tsx_adjustment_colorgrade_wheels_lift => "tsx.adjustment.colorGrade.wheels.lift",
    tsx_adjustment_colorgrade_wheels_lift_b => "tsx.adjustment.colorGrade.wheels.lift.b",
    tsx_adjustment_colorgrade_wheels_lift_g => "tsx.adjustment.colorGrade.wheels.lift.g",
    tsx_adjustment_colorgrade_wheels_lift_r => "tsx.adjustment.colorGrade.wheels.lift.r",
    tsx_adjustment_colorgrade_wheels_lift_y => "tsx.adjustment.colorGrade.wheels.lift.y",
    tsx_adjustment_colorgrade_wheels_offset => "tsx.adjustment.colorGrade.wheels.offset",
    tsx_adjustment_colorgrade_wheels_offset_b => "tsx.adjustment.colorGrade.wheels.offset.b",
    tsx_adjustment_colorgrade_wheels_offset_g => "tsx.adjustment.colorGrade.wheels.offset.g",
    tsx_adjustment_colorgrade_wheels_offset_r => "tsx.adjustment.colorGrade.wheels.offset.r",
    tsx_adjustment_colorgrade_wheels_offset_y => "tsx.adjustment.colorGrade.wheels.offset.y",
    tsx_adjustment_colorgrading => "tsx.adjustment.colorGrading",
    tsx_adjustment_colorgrading_brightness => "tsx.adjustment.colorGrading.brightness",
    tsx_adjustment_colorgrading_contrast => "tsx.adjustment.colorGrading.contrast",
    tsx_adjustment_colorgrading_exposure => "tsx.adjustment.colorGrading.exposure",
    tsx_adjustment_colorgrading_gamma => "tsx.adjustment.colorGrading.gamma",
    tsx_adjustment_colorgrading_highlights => "tsx.adjustment.colorGrading.highlights",
    tsx_adjustment_colorgrading_saturation => "tsx.adjustment.colorGrading.saturation",
    tsx_adjustment_colorgrading_shadows => "tsx.adjustment.colorGrading.shadows",
    tsx_adjustment_colorgrading_temperature => "tsx.adjustment.colorGrading.temperature",
    tsx_adjustment_colorgrading_tint => "tsx.adjustment.colorGrading.tint",
    tsx_adjustment_colorgrading_vibrance => "tsx.adjustment.colorGrading.vibrance",
    tsx_adjustment_crop => "tsx.adjustment.crop",
    tsx_adjustment_crop_bottom => "tsx.adjustment.crop.bottom",
    tsx_adjustment_crop_left => "tsx.adjustment.crop.left",
    tsx_adjustment_crop_right => "tsx.adjustment.crop.right",
    tsx_adjustment_crop_top => "tsx.adjustment.crop.top",
    tsx_adjustment_effects => "tsx.adjustment.effects",
    tsx_adjustment_effects_id => "tsx.adjustment.effects.id",
    tsx_adjustment_effects_type => "tsx.adjustment.effects.type",
    tsx_adjustment_effects_unknownattributes => "tsx.adjustment.effects.unknownAttributes",
    tsx_adjustment_end => "tsx.adjustment.end",
    tsx_adjustment_gaussianblur => "tsx.adjustment.gaussianBlur",
    tsx_adjustment_hidden => "tsx.adjustment.hidden",
    tsx_adjustment_id => "tsx.adjustment.id",
    tsx_adjustment_in => "tsx.adjustment.in",
    tsx_adjustment_keyframetracks => "tsx.adjustment.keyframeTracks",
    tsx_adjustment_keyframetracks_easing => "tsx.adjustment.keyframeTracks.easing",
    tsx_adjustment_keyframetracks_keyframes => "tsx.adjustment.keyframeTracks.keyframes",
    tsx_adjustment_keyframetracks_keyframes_time => "tsx.adjustment.keyframeTracks.keyframes.time",
    tsx_adjustment_keyframetracks_keyframes_value => "tsx.adjustment.keyframeTracks.keyframes.value",
    tsx_adjustment_keyframetracks_property => "tsx.adjustment.keyframeTracks.property",
    tsx_adjustment_layoutpresetid => "tsx.adjustment.layoutPresetId",
    tsx_adjustment_layoutslots => "tsx.adjustment.layoutSlots",
    tsx_adjustment_lutintensity => "tsx.adjustment.lutIntensity",
    tsx_adjustment_lutpresetid => "tsx.adjustment.lutPresetId",
    tsx_adjustment_name => "tsx.adjustment.name",
    tsx_adjustment_opacity => "tsx.adjustment.opacity",
    tsx_adjustment_out => "tsx.adjustment.out",
    tsx_adjustment_pending => "tsx.adjustment.pending",
    tsx_adjustment_start => "tsx.adjustment.start",
    tsx_adjustment_transform => "tsx.adjustment.transform",
    tsx_adjustment_transform_flipx => "tsx.adjustment.transform.flipX",
    tsx_adjustment_transform_rotation => "tsx.adjustment.transform.rotation",
    tsx_adjustment_transform_scale => "tsx.adjustment.transform.scale",
    tsx_adjustment_transform_x => "tsx.adjustment.transform.x",
    tsx_adjustment_transform_y => "tsx.adjustment.transform.y",
    tsx_adjustment_transitionin => "tsx.adjustment.transitionIn",
    tsx_adjustment_transitionin_duration => "tsx.adjustment.transitionIn.duration",
    tsx_adjustment_transitionin_type => "tsx.adjustment.transitionIn.type",
    tsx_adjustment_transitionin_unknownattributes => "tsx.adjustment.transitionIn.unknownAttributes",
    tsx_adjustment_transitionout => "tsx.adjustment.transitionOut",
    tsx_adjustment_transitionout_duration => "tsx.adjustment.transitionOut.duration",
    tsx_adjustment_transitionout_type => "tsx.adjustment.transitionOut.type",
    tsx_adjustment_transitionout_unknownattributes => "tsx.adjustment.transitionOut.unknownAttributes",
    tsx_adjustment_unknownattributes => "tsx.adjustment.unknownAttributes",
    tsx_adjustment_zindex => "tsx.adjustment.zIndex",
    tsx_adjustment_zoomcenterx => "tsx.adjustment.zoomCenterX",
    tsx_adjustment_zoomcentery => "tsx.adjustment.zoomCenterY",
    tsx_adjustment_zoomeaseduration => "tsx.adjustment.zoomEaseDuration",
    tsx_adjustment_zoomscale => "tsx.adjustment.zoomScale",
    tsx_audio => "tsx.audio",
    tsx_audio_audiofadein => "tsx.audio.audioFadeIn",
    tsx_audio_audiofadein_duration => "tsx.audio.audioFadeIn.duration",
    tsx_audio_audiofadein_easing => "tsx.audio.audioFadeIn.easing",
    tsx_audio_audiofadeout => "tsx.audio.audioFadeOut",
    tsx_audio_audiofadeout_duration => "tsx.audio.audioFadeOut.duration",
    tsx_audio_audiofadeout_easing => "tsx.audio.audioFadeOut.easing",
    tsx_audio_blendmode => "tsx.audio.blendMode",
    tsx_audio_borderradius => "tsx.audio.borderRadius",
    tsx_audio_captioncomposition => "tsx.audio.captionComposition",
    tsx_audio_captioncomposition_fallback => "tsx.audio.captionComposition.fallback",
    tsx_audio_captioncomposition_mode => "tsx.audio.captionComposition.mode",
    tsx_audio_crop => "tsx.audio.crop",
    tsx_audio_crop_bottom => "tsx.audio.crop.bottom",
    tsx_audio_crop_left => "tsx.audio.crop.left",
    tsx_audio_crop_right => "tsx.audio.crop.right",
    tsx_audio_crop_top => "tsx.audio.crop.top",
    tsx_audio_effects => "tsx.audio.effects",
    tsx_audio_effects_id => "tsx.audio.effects.id",
    tsx_audio_effects_type => "tsx.audio.effects.type",
    tsx_audio_effects_unknownattributes => "tsx.audio.effects.unknownAttributes",
    tsx_audio_end => "tsx.audio.end",
    tsx_audio_gaussianblur => "tsx.audio.gaussianBlur",
    tsx_audio_hidden => "tsx.audio.hidden",
    tsx_audio_id => "tsx.audio.id",
    tsx_audio_in => "tsx.audio.in",
    tsx_audio_keyframetracks => "tsx.audio.keyframeTracks",
    tsx_audio_keyframetracks_easing => "tsx.audio.keyframeTracks.easing",
    tsx_audio_keyframetracks_keyframes => "tsx.audio.keyframeTracks.keyframes",
    tsx_audio_keyframetracks_keyframes_time => "tsx.audio.keyframeTracks.keyframes.time",
    tsx_audio_keyframetracks_keyframes_value => "tsx.audio.keyframeTracks.keyframes.value",
    tsx_audio_keyframetracks_property => "tsx.audio.keyframeTracks.property",
    tsx_audio_muted => "tsx.audio.muted",
    tsx_audio_name => "tsx.audio.name",
    tsx_audio_opacity => "tsx.audio.opacity",
    tsx_audio_out => "tsx.audio.out",
    tsx_audio_pending => "tsx.audio.pending",
    tsx_audio_playbackdirection => "tsx.audio.playbackDirection",
    tsx_audio_playbackspeed => "tsx.audio.playbackSpeed",
    tsx_audio_src => "tsx.audio.src",
    tsx_audio_start => "tsx.audio.start",
    tsx_audio_transform => "tsx.audio.transform",
    tsx_audio_transform_flipx => "tsx.audio.transform.flipX",
    tsx_audio_transform_rotation => "tsx.audio.transform.rotation",
    tsx_audio_transform_scale => "tsx.audio.transform.scale",
    tsx_audio_transform_x => "tsx.audio.transform.x",
    tsx_audio_transform_y => "tsx.audio.transform.y",
    tsx_audio_transitionin => "tsx.audio.transitionIn",
    tsx_audio_transitionin_duration => "tsx.audio.transitionIn.duration",
    tsx_audio_transitionin_type => "tsx.audio.transitionIn.type",
    tsx_audio_transitionin_unknownattributes => "tsx.audio.transitionIn.unknownAttributes",
    tsx_audio_transitionout => "tsx.audio.transitionOut",
    tsx_audio_transitionout_duration => "tsx.audio.transitionOut.duration",
    tsx_audio_transitionout_type => "tsx.audio.transitionOut.type",
    tsx_audio_transitionout_unknownattributes => "tsx.audio.transitionOut.unknownAttributes",
    tsx_audio_unknownattributes => "tsx.audio.unknownAttributes",
    tsx_audio_volume => "tsx.audio.volume",
    tsx_audio_zindex => "tsx.audio.zIndex",
    tsx_caption => "tsx.caption",
    tsx_caption_blendmode => "tsx.caption.blendMode",
    tsx_caption_borderradius => "tsx.caption.borderRadius",
    tsx_caption_captioncomposition => "tsx.caption.captionComposition",
    tsx_caption_captioncomposition_fallback => "tsx.caption.captionComposition.fallback",
    tsx_caption_captioncomposition_mode => "tsx.caption.captionComposition.mode",
    tsx_caption_captionfontfamily => "tsx.caption.captionFontFamily",
    tsx_caption_captionfontsize => "tsx.caption.captionFontSize",
    tsx_caption_captionhighlightcolor => "tsx.caption.captionHighlightColor",
    tsx_caption_captionposition => "tsx.caption.captionPosition",
    tsx_caption_captionpresetid => "tsx.caption.captionPresetId",
    tsx_caption_captionsegments => "tsx.caption.captionSegments",
    tsx_caption_captionsegments_endtime => "tsx.caption.captionSegments.endTime",
    tsx_caption_captionsegments_id => "tsx.caption.captionSegments.id",
    tsx_caption_captionsegments_starttime => "tsx.caption.captionSegments.startTime",
    tsx_caption_captionsegments_text => "tsx.caption.captionSegments.text",
    tsx_caption_captionsegments_wordtimings => "tsx.caption.captionSegments.wordTimings",
    tsx_caption_captionsegments_wordtimings_end => "tsx.caption.captionSegments.wordTimings.end",
    tsx_caption_captionsegments_wordtimings_start => "tsx.caption.captionSegments.wordTimings.start",
    tsx_caption_captionsegments_wordtimings_word => "tsx.caption.captionSegments.wordTimings.word",
    tsx_caption_captiontext => "tsx.caption.captionText",
    tsx_caption_captiontextcolor => "tsx.caption.captionTextColor",
    tsx_caption_captionwordtimings => "tsx.caption.captionWordTimings",
    tsx_caption_crop => "tsx.caption.crop",
    tsx_caption_crop_bottom => "tsx.caption.crop.bottom",
    tsx_caption_crop_left => "tsx.caption.crop.left",
    tsx_caption_crop_right => "tsx.caption.crop.right",
    tsx_caption_crop_top => "tsx.caption.crop.top",
    tsx_caption_effects => "tsx.caption.effects",
    tsx_caption_effects_id => "tsx.caption.effects.id",
    tsx_caption_effects_type => "tsx.caption.effects.type",
    tsx_caption_effects_unknownattributes => "tsx.caption.effects.unknownAttributes",
    tsx_caption_end => "tsx.caption.end",
    tsx_caption_gaussianblur => "tsx.caption.gaussianBlur",
    tsx_caption_hidden => "tsx.caption.hidden",
    tsx_caption_id => "tsx.caption.id",
    tsx_caption_in => "tsx.caption.in",
    tsx_caption_keyframetracks => "tsx.caption.keyframeTracks",
    tsx_caption_keyframetracks_easing => "tsx.caption.keyframeTracks.easing",
    tsx_caption_keyframetracks_keyframes => "tsx.caption.keyframeTracks.keyframes",
    tsx_caption_keyframetracks_keyframes_time => "tsx.caption.keyframeTracks.keyframes.time",
    tsx_caption_keyframetracks_keyframes_value => "tsx.caption.keyframeTracks.keyframes.value",
    tsx_caption_keyframetracks_property => "tsx.caption.keyframeTracks.property",
    tsx_caption_name => "tsx.caption.name",
    tsx_caption_opacity => "tsx.caption.opacity",
    tsx_caption_out => "tsx.caption.out",
    tsx_caption_pending => "tsx.caption.pending",
    tsx_caption_start => "tsx.caption.start",
    tsx_caption_transform => "tsx.caption.transform",
    tsx_caption_transform_flipx => "tsx.caption.transform.flipX",
    tsx_caption_transform_rotation => "tsx.caption.transform.rotation",
    tsx_caption_transform_scale => "tsx.caption.transform.scale",
    tsx_caption_transform_x => "tsx.caption.transform.x",
    tsx_caption_transform_y => "tsx.caption.transform.y",
    tsx_caption_transitionin => "tsx.caption.transitionIn",
    tsx_caption_transitionin_duration => "tsx.caption.transitionIn.duration",
    tsx_caption_transitionin_type => "tsx.caption.transitionIn.type",
    tsx_caption_transitionin_unknownattributes => "tsx.caption.transitionIn.unknownAttributes",
    tsx_caption_transitionout => "tsx.caption.transitionOut",
    tsx_caption_transitionout_duration => "tsx.caption.transitionOut.duration",
    tsx_caption_transitionout_type => "tsx.caption.transitionOut.type",
    tsx_caption_transitionout_unknownattributes => "tsx.caption.transitionOut.unknownAttributes",
    tsx_caption_unknownattributes => "tsx.caption.unknownAttributes",
    tsx_caption_zindex => "tsx.caption.zIndex",
    tsx_clip => "tsx.clip",
    tsx_clip_audiofadein => "tsx.clip.audioFadeIn",
    tsx_clip_audiofadein_duration => "tsx.clip.audioFadeIn.duration",
    tsx_clip_audiofadein_easing => "tsx.clip.audioFadeIn.easing",
    tsx_clip_audiofadeout => "tsx.clip.audioFadeOut",
    tsx_clip_audiofadeout_duration => "tsx.clip.audioFadeOut.duration",
    tsx_clip_audiofadeout_easing => "tsx.clip.audioFadeOut.easing",
    tsx_clip_autoreframe => "tsx.clip.autoReframe",
    tsx_clip_backgroundremoval => "tsx.clip.backgroundRemoval",
    tsx_clip_blendmode => "tsx.clip.blendMode",
    tsx_clip_borderradius => "tsx.clip.borderRadius",
    tsx_clip_captioncomposition => "tsx.clip.captionComposition",
    tsx_clip_captioncomposition_fallback => "tsx.clip.captionComposition.fallback",
    tsx_clip_captioncomposition_mode => "tsx.clip.captionComposition.mode",
    tsx_clip_colorgrade => "tsx.clip.colorGrade",
    tsx_clip_colorgrade_curves => "tsx.clip.colorGrade.curves",
    tsx_clip_colorgrade_curves_blue => "tsx.clip.colorGrade.curves.blue",
    tsx_clip_colorgrade_curves_green => "tsx.clip.colorGrade.curves.green",
    tsx_clip_colorgrade_curves_huevshue => "tsx.clip.colorGrade.curves.hueVsHue",
    tsx_clip_colorgrade_curves_huevslum => "tsx.clip.colorGrade.curves.hueVsLum",
    tsx_clip_colorgrade_curves_huevssat => "tsx.clip.colorGrade.curves.hueVsSat",
    tsx_clip_colorgrade_curves_lumvssat => "tsx.clip.colorGrade.curves.lumVsSat",
    tsx_clip_colorgrade_curves_master => "tsx.clip.colorGrade.curves.master",
    tsx_clip_colorgrade_curves_red => "tsx.clip.colorGrade.curves.red",
    tsx_clip_colorgrade_lut => "tsx.clip.colorGrade.lut",
    tsx_clip_colorgrade_lut_file => "tsx.clip.colorGrade.lut.file",
    tsx_clip_colorgrade_lut_intensity => "tsx.clip.colorGrade.lut.intensity",
    tsx_clip_colorgrade_lut_preset => "tsx.clip.colorGrade.lut.preset",
    tsx_clip_colorgrade_lut_stage => "tsx.clip.colorGrade.lut.stage",
    tsx_clip_colorgrade_match => "tsx.clip.colorGrade.match",
    tsx_clip_colorgrade_match_at => "tsx.clip.colorGrade.match.at",
    tsx_clip_colorgrade_match_frame => "tsx.clip.colorGrade.match.frame",
    tsx_clip_colorgrade_match_reference => "tsx.clip.colorGrade.match.reference",
    tsx_clip_colorgrade_match_strength => "tsx.clip.colorGrade.match.strength",
    tsx_clip_colorgrade_saturation => "tsx.clip.colorGrade.saturation",
    tsx_clip_colorgrade_wheels => "tsx.clip.colorGrade.wheels",
    tsx_clip_colorgrade_wheels_gain => "tsx.clip.colorGrade.wheels.gain",
    tsx_clip_colorgrade_wheels_gain_b => "tsx.clip.colorGrade.wheels.gain.b",
    tsx_clip_colorgrade_wheels_gain_g => "tsx.clip.colorGrade.wheels.gain.g",
    tsx_clip_colorgrade_wheels_gain_r => "tsx.clip.colorGrade.wheels.gain.r",
    tsx_clip_colorgrade_wheels_gain_y => "tsx.clip.colorGrade.wheels.gain.y",
    tsx_clip_colorgrade_wheels_gamma => "tsx.clip.colorGrade.wheels.gamma",
    tsx_clip_colorgrade_wheels_gamma_b => "tsx.clip.colorGrade.wheels.gamma.b",
    tsx_clip_colorgrade_wheels_gamma_g => "tsx.clip.colorGrade.wheels.gamma.g",
    tsx_clip_colorgrade_wheels_gamma_r => "tsx.clip.colorGrade.wheels.gamma.r",
    tsx_clip_colorgrade_wheels_gamma_y => "tsx.clip.colorGrade.wheels.gamma.y",
    tsx_clip_colorgrade_wheels_lift => "tsx.clip.colorGrade.wheels.lift",
    tsx_clip_colorgrade_wheels_lift_b => "tsx.clip.colorGrade.wheels.lift.b",
    tsx_clip_colorgrade_wheels_lift_g => "tsx.clip.colorGrade.wheels.lift.g",
    tsx_clip_colorgrade_wheels_lift_r => "tsx.clip.colorGrade.wheels.lift.r",
    tsx_clip_colorgrade_wheels_lift_y => "tsx.clip.colorGrade.wheels.lift.y",
    tsx_clip_colorgrade_wheels_offset => "tsx.clip.colorGrade.wheels.offset",
    tsx_clip_colorgrade_wheels_offset_b => "tsx.clip.colorGrade.wheels.offset.b",
    tsx_clip_colorgrade_wheels_offset_g => "tsx.clip.colorGrade.wheels.offset.g",
    tsx_clip_colorgrade_wheels_offset_r => "tsx.clip.colorGrade.wheels.offset.r",
    tsx_clip_colorgrade_wheels_offset_y => "tsx.clip.colorGrade.wheels.offset.y",
    tsx_clip_colorgrading => "tsx.clip.colorGrading",
    tsx_clip_colorgrading_brightness => "tsx.clip.colorGrading.brightness",
    tsx_clip_colorgrading_contrast => "tsx.clip.colorGrading.contrast",
    tsx_clip_colorgrading_exposure => "tsx.clip.colorGrading.exposure",
    tsx_clip_colorgrading_gamma => "tsx.clip.colorGrading.gamma",
    tsx_clip_colorgrading_highlights => "tsx.clip.colorGrading.highlights",
    tsx_clip_colorgrading_saturation => "tsx.clip.colorGrading.saturation",
    tsx_clip_colorgrading_shadows => "tsx.clip.colorGrading.shadows",
    tsx_clip_colorgrading_temperature => "tsx.clip.colorGrading.temperature",
    tsx_clip_colorgrading_tint => "tsx.clip.colorGrading.tint",
    tsx_clip_colorgrading_vibrance => "tsx.clip.colorGrading.vibrance",
    tsx_clip_crop => "tsx.clip.crop",
    tsx_clip_crop_bottom => "tsx.clip.crop.bottom",
    tsx_clip_crop_left => "tsx.clip.crop.left",
    tsx_clip_crop_right => "tsx.clip.crop.right",
    tsx_clip_crop_top => "tsx.clip.crop.top",
    tsx_clip_effects => "tsx.clip.effects",
    tsx_clip_effects_id => "tsx.clip.effects.id",
    tsx_clip_effects_type => "tsx.clip.effects.type",
    tsx_clip_effects_unknownattributes => "tsx.clip.effects.unknownAttributes",
    tsx_clip_end => "tsx.clip.end",
    tsx_clip_gaussianblur => "tsx.clip.gaussianBlur",
    tsx_clip_hidden => "tsx.clip.hidden",
    tsx_clip_id => "tsx.clip.id",
    tsx_clip_in => "tsx.clip.in",
    tsx_clip_keyframetracks => "tsx.clip.keyframeTracks",
    tsx_clip_keyframetracks_easing => "tsx.clip.keyframeTracks.easing",
    tsx_clip_keyframetracks_keyframes => "tsx.clip.keyframeTracks.keyframes",
    tsx_clip_keyframetracks_keyframes_time => "tsx.clip.keyframeTracks.keyframes.time",
    tsx_clip_keyframetracks_keyframes_value => "tsx.clip.keyframeTracks.keyframes.value",
    tsx_clip_keyframetracks_property => "tsx.clip.keyframeTracks.property",
    tsx_clip_muted => "tsx.clip.muted",
    tsx_clip_name => "tsx.clip.name",
    tsx_clip_opacity => "tsx.clip.opacity",
    tsx_clip_out => "tsx.clip.out",
    tsx_clip_pending => "tsx.clip.pending",
    tsx_clip_playbackdirection => "tsx.clip.playbackDirection",
    tsx_clip_playbackspeed => "tsx.clip.playbackSpeed",
    tsx_clip_src => "tsx.clip.src",
    tsx_clip_start => "tsx.clip.start",
    tsx_clip_subjectocclusion => "tsx.clip.subjectOcclusion",
    tsx_clip_transform => "tsx.clip.transform",
    tsx_clip_transform_flipx => "tsx.clip.transform.flipX",
    tsx_clip_transform_rotation => "tsx.clip.transform.rotation",
    tsx_clip_transform_scale => "tsx.clip.transform.scale",
    tsx_clip_transform_x => "tsx.clip.transform.x",
    tsx_clip_transform_y => "tsx.clip.transform.y",
    tsx_clip_transitionin => "tsx.clip.transitionIn",
    tsx_clip_transitionin_duration => "tsx.clip.transitionIn.duration",
    tsx_clip_transitionin_type => "tsx.clip.transitionIn.type",
    tsx_clip_transitionin_unknownattributes => "tsx.clip.transitionIn.unknownAttributes",
    tsx_clip_transitionout => "tsx.clip.transitionOut",
    tsx_clip_transitionout_duration => "tsx.clip.transitionOut.duration",
    tsx_clip_transitionout_type => "tsx.clip.transitionOut.type",
    tsx_clip_transitionout_unknownattributes => "tsx.clip.transitionOut.unknownAttributes",
    tsx_clip_unknownattributes => "tsx.clip.unknownAttributes",
    tsx_clip_volume => "tsx.clip.volume",
    tsx_clip_zindex => "tsx.clip.zIndex",
    tsx_code => "tsx.code",
    tsx_code_blendmode => "tsx.code.blendMode",
    tsx_code_borderradius => "tsx.code.borderRadius",
    tsx_code_captioncomposition => "tsx.code.captionComposition",
    tsx_code_captioncomposition_fallback => "tsx.code.captionComposition.fallback",
    tsx_code_captioncomposition_mode => "tsx.code.captionComposition.mode",
    tsx_code_codecomposition => "tsx.code.codeComposition",
    tsx_code_codecomposition_assets => "tsx.code.codeComposition.assets",
    tsx_code_codecomposition_assets_in => "tsx.code.codeComposition.assets.in",
    tsx_code_codecomposition_assets_loop => "tsx.code.codeComposition.assets.loop",
    tsx_code_codecomposition_assets_src => "tsx.code.codeComposition.assets.src",
    tsx_code_codecomposition_height => "tsx.code.codeComposition.height",
    tsx_code_codecomposition_props => "tsx.code.codeComposition.props",
    tsx_code_codecomposition_source => "tsx.code.codeComposition.source",
    tsx_code_codecomposition_template => "tsx.code.codeComposition.template",
    tsx_code_codecomposition_width => "tsx.code.codeComposition.width",
    tsx_code_crop => "tsx.code.crop",
    tsx_code_crop_bottom => "tsx.code.crop.bottom",
    tsx_code_crop_left => "tsx.code.crop.left",
    tsx_code_crop_right => "tsx.code.crop.right",
    tsx_code_crop_top => "tsx.code.crop.top",
    tsx_code_effects => "tsx.code.effects",
    tsx_code_effects_id => "tsx.code.effects.id",
    tsx_code_effects_type => "tsx.code.effects.type",
    tsx_code_effects_unknownattributes => "tsx.code.effects.unknownAttributes",
    tsx_code_end => "tsx.code.end",
    tsx_code_gaussianblur => "tsx.code.gaussianBlur",
    tsx_code_hidden => "tsx.code.hidden",
    tsx_code_id => "tsx.code.id",
    tsx_code_in => "tsx.code.in",
    tsx_code_keyframetracks => "tsx.code.keyframeTracks",
    tsx_code_keyframetracks_easing => "tsx.code.keyframeTracks.easing",
    tsx_code_keyframetracks_keyframes => "tsx.code.keyframeTracks.keyframes",
    tsx_code_keyframetracks_keyframes_time => "tsx.code.keyframeTracks.keyframes.time",
    tsx_code_keyframetracks_keyframes_value => "tsx.code.keyframeTracks.keyframes.value",
    tsx_code_keyframetracks_property => "tsx.code.keyframeTracks.property",
    tsx_code_name => "tsx.code.name",
    tsx_code_opacity => "tsx.code.opacity",
    tsx_code_out => "tsx.code.out",
    tsx_code_pending => "tsx.code.pending",
    tsx_code_start => "tsx.code.start",
    tsx_code_transform => "tsx.code.transform",
    tsx_code_transform_flipx => "tsx.code.transform.flipX",
    tsx_code_transform_rotation => "tsx.code.transform.rotation",
    tsx_code_transform_scale => "tsx.code.transform.scale",
    tsx_code_transform_x => "tsx.code.transform.x",
    tsx_code_transform_y => "tsx.code.transform.y",
    tsx_code_transitionin => "tsx.code.transitionIn",
    tsx_code_transitionin_duration => "tsx.code.transitionIn.duration",
    tsx_code_transitionin_type => "tsx.code.transitionIn.type",
    tsx_code_transitionin_unknownattributes => "tsx.code.transitionIn.unknownAttributes",
    tsx_code_transitionout => "tsx.code.transitionOut",
    tsx_code_transitionout_duration => "tsx.code.transitionOut.duration",
    tsx_code_transitionout_type => "tsx.code.transitionOut.type",
    tsx_code_transitionout_unknownattributes => "tsx.code.transitionOut.unknownAttributes",
    tsx_code_unknownattributes => "tsx.code.unknownAttributes",
    tsx_code_zindex => "tsx.code.zIndex",
    tsx_image => "tsx.image",
    tsx_image_autoreframe => "tsx.image.autoReframe",
    tsx_image_backgroundremoval => "tsx.image.backgroundRemoval",
    tsx_image_blendmode => "tsx.image.blendMode",
    tsx_image_borderradius => "tsx.image.borderRadius",
    tsx_image_captioncomposition => "tsx.image.captionComposition",
    tsx_image_captioncomposition_fallback => "tsx.image.captionComposition.fallback",
    tsx_image_captioncomposition_mode => "tsx.image.captionComposition.mode",
    tsx_image_colorgrade => "tsx.image.colorGrade",
    tsx_image_colorgrade_curves => "tsx.image.colorGrade.curves",
    tsx_image_colorgrade_curves_blue => "tsx.image.colorGrade.curves.blue",
    tsx_image_colorgrade_curves_green => "tsx.image.colorGrade.curves.green",
    tsx_image_colorgrade_curves_huevshue => "tsx.image.colorGrade.curves.hueVsHue",
    tsx_image_colorgrade_curves_huevslum => "tsx.image.colorGrade.curves.hueVsLum",
    tsx_image_colorgrade_curves_huevssat => "tsx.image.colorGrade.curves.hueVsSat",
    tsx_image_colorgrade_curves_lumvssat => "tsx.image.colorGrade.curves.lumVsSat",
    tsx_image_colorgrade_curves_master => "tsx.image.colorGrade.curves.master",
    tsx_image_colorgrade_curves_red => "tsx.image.colorGrade.curves.red",
    tsx_image_colorgrade_lut => "tsx.image.colorGrade.lut",
    tsx_image_colorgrade_lut_file => "tsx.image.colorGrade.lut.file",
    tsx_image_colorgrade_lut_intensity => "tsx.image.colorGrade.lut.intensity",
    tsx_image_colorgrade_lut_preset => "tsx.image.colorGrade.lut.preset",
    tsx_image_colorgrade_lut_stage => "tsx.image.colorGrade.lut.stage",
    tsx_image_colorgrade_match => "tsx.image.colorGrade.match",
    tsx_image_colorgrade_match_at => "tsx.image.colorGrade.match.at",
    tsx_image_colorgrade_match_frame => "tsx.image.colorGrade.match.frame",
    tsx_image_colorgrade_match_reference => "tsx.image.colorGrade.match.reference",
    tsx_image_colorgrade_match_strength => "tsx.image.colorGrade.match.strength",
    tsx_image_colorgrade_saturation => "tsx.image.colorGrade.saturation",
    tsx_image_colorgrade_wheels => "tsx.image.colorGrade.wheels",
    tsx_image_colorgrade_wheels_gain => "tsx.image.colorGrade.wheels.gain",
    tsx_image_colorgrade_wheels_gain_b => "tsx.image.colorGrade.wheels.gain.b",
    tsx_image_colorgrade_wheels_gain_g => "tsx.image.colorGrade.wheels.gain.g",
    tsx_image_colorgrade_wheels_gain_r => "tsx.image.colorGrade.wheels.gain.r",
    tsx_image_colorgrade_wheels_gain_y => "tsx.image.colorGrade.wheels.gain.y",
    tsx_image_colorgrade_wheels_gamma => "tsx.image.colorGrade.wheels.gamma",
    tsx_image_colorgrade_wheels_gamma_b => "tsx.image.colorGrade.wheels.gamma.b",
    tsx_image_colorgrade_wheels_gamma_g => "tsx.image.colorGrade.wheels.gamma.g",
    tsx_image_colorgrade_wheels_gamma_r => "tsx.image.colorGrade.wheels.gamma.r",
    tsx_image_colorgrade_wheels_gamma_y => "tsx.image.colorGrade.wheels.gamma.y",
    tsx_image_colorgrade_wheels_lift => "tsx.image.colorGrade.wheels.lift",
    tsx_image_colorgrade_wheels_lift_b => "tsx.image.colorGrade.wheels.lift.b",
    tsx_image_colorgrade_wheels_lift_g => "tsx.image.colorGrade.wheels.lift.g",
    tsx_image_colorgrade_wheels_lift_r => "tsx.image.colorGrade.wheels.lift.r",
    tsx_image_colorgrade_wheels_lift_y => "tsx.image.colorGrade.wheels.lift.y",
    tsx_image_colorgrade_wheels_offset => "tsx.image.colorGrade.wheels.offset",
    tsx_image_colorgrade_wheels_offset_b => "tsx.image.colorGrade.wheels.offset.b",
    tsx_image_colorgrade_wheels_offset_g => "tsx.image.colorGrade.wheels.offset.g",
    tsx_image_colorgrade_wheels_offset_r => "tsx.image.colorGrade.wheels.offset.r",
    tsx_image_colorgrade_wheels_offset_y => "tsx.image.colorGrade.wheels.offset.y",
    tsx_image_colorgrading => "tsx.image.colorGrading",
    tsx_image_colorgrading_brightness => "tsx.image.colorGrading.brightness",
    tsx_image_colorgrading_contrast => "tsx.image.colorGrading.contrast",
    tsx_image_colorgrading_exposure => "tsx.image.colorGrading.exposure",
    tsx_image_colorgrading_gamma => "tsx.image.colorGrading.gamma",
    tsx_image_colorgrading_highlights => "tsx.image.colorGrading.highlights",
    tsx_image_colorgrading_saturation => "tsx.image.colorGrading.saturation",
    tsx_image_colorgrading_shadows => "tsx.image.colorGrading.shadows",
    tsx_image_colorgrading_temperature => "tsx.image.colorGrading.temperature",
    tsx_image_colorgrading_tint => "tsx.image.colorGrading.tint",
    tsx_image_colorgrading_vibrance => "tsx.image.colorGrading.vibrance",
    tsx_image_crop => "tsx.image.crop",
    tsx_image_crop_bottom => "tsx.image.crop.bottom",
    tsx_image_crop_left => "tsx.image.crop.left",
    tsx_image_crop_right => "tsx.image.crop.right",
    tsx_image_crop_top => "tsx.image.crop.top",
    tsx_image_effects => "tsx.image.effects",
    tsx_image_effects_id => "tsx.image.effects.id",
    tsx_image_effects_type => "tsx.image.effects.type",
    tsx_image_effects_unknownattributes => "tsx.image.effects.unknownAttributes",
    tsx_image_end => "tsx.image.end",
    tsx_image_gaussianblur => "tsx.image.gaussianBlur",
    tsx_image_hidden => "tsx.image.hidden",
    tsx_image_id => "tsx.image.id",
    tsx_image_in => "tsx.image.in",
    tsx_image_keyframetracks => "tsx.image.keyframeTracks",
    tsx_image_keyframetracks_easing => "tsx.image.keyframeTracks.easing",
    tsx_image_keyframetracks_keyframes => "tsx.image.keyframeTracks.keyframes",
    tsx_image_keyframetracks_keyframes_time => "tsx.image.keyframeTracks.keyframes.time",
    tsx_image_keyframetracks_keyframes_value => "tsx.image.keyframeTracks.keyframes.value",
    tsx_image_keyframetracks_property => "tsx.image.keyframeTracks.property",
    tsx_image_name => "tsx.image.name",
    tsx_image_opacity => "tsx.image.opacity",
    tsx_image_out => "tsx.image.out",
    tsx_image_pending => "tsx.image.pending",
    tsx_image_src => "tsx.image.src",
    tsx_image_start => "tsx.image.start",
    tsx_image_subjectocclusion => "tsx.image.subjectOcclusion",
    tsx_image_transform => "tsx.image.transform",
    tsx_image_transform_flipx => "tsx.image.transform.flipX",
    tsx_image_transform_rotation => "tsx.image.transform.rotation",
    tsx_image_transform_scale => "tsx.image.transform.scale",
    tsx_image_transform_x => "tsx.image.transform.x",
    tsx_image_transform_y => "tsx.image.transform.y",
    tsx_image_transitionin => "tsx.image.transitionIn",
    tsx_image_transitionin_duration => "tsx.image.transitionIn.duration",
    tsx_image_transitionin_type => "tsx.image.transitionIn.type",
    tsx_image_transitionin_unknownattributes => "tsx.image.transitionIn.unknownAttributes",
    tsx_image_transitionout => "tsx.image.transitionOut",
    tsx_image_transitionout_duration => "tsx.image.transitionOut.duration",
    tsx_image_transitionout_type => "tsx.image.transitionOut.type",
    tsx_image_transitionout_unknownattributes => "tsx.image.transitionOut.unknownAttributes",
    tsx_image_unknownattributes => "tsx.image.unknownAttributes",
    tsx_image_zindex => "tsx.image.zIndex",
    tsx_shader => "tsx.shader",
    tsx_shader_blendmode => "tsx.shader.blendMode",
    tsx_shader_borderradius => "tsx.shader.borderRadius",
    tsx_shader_captioncomposition => "tsx.shader.captionComposition",
    tsx_shader_captioncomposition_fallback => "tsx.shader.captionComposition.fallback",
    tsx_shader_captioncomposition_mode => "tsx.shader.captionComposition.mode",
    tsx_shader_crop => "tsx.shader.crop",
    tsx_shader_crop_bottom => "tsx.shader.crop.bottom",
    tsx_shader_crop_left => "tsx.shader.crop.left",
    tsx_shader_crop_right => "tsx.shader.crop.right",
    tsx_shader_crop_top => "tsx.shader.crop.top",
    tsx_shader_effects => "tsx.shader.effects",
    tsx_shader_effects_id => "tsx.shader.effects.id",
    tsx_shader_effects_type => "tsx.shader.effects.type",
    tsx_shader_effects_unknownattributes => "tsx.shader.effects.unknownAttributes",
    tsx_shader_end => "tsx.shader.end",
    tsx_shader_gaussianblur => "tsx.shader.gaussianBlur",
    tsx_shader_hidden => "tsx.shader.hidden",
    tsx_shader_id => "tsx.shader.id",
    tsx_shader_in => "tsx.shader.in",
    tsx_shader_keyframetracks => "tsx.shader.keyframeTracks",
    tsx_shader_keyframetracks_easing => "tsx.shader.keyframeTracks.easing",
    tsx_shader_keyframetracks_keyframes => "tsx.shader.keyframeTracks.keyframes",
    tsx_shader_keyframetracks_keyframes_time => "tsx.shader.keyframeTracks.keyframes.time",
    tsx_shader_keyframetracks_keyframes_value => "tsx.shader.keyframeTracks.keyframes.value",
    tsx_shader_keyframetracks_property => "tsx.shader.keyframeTracks.property",
    tsx_shader_name => "tsx.shader.name",
    tsx_shader_opacity => "tsx.shader.opacity",
    tsx_shader_out => "tsx.shader.out",
    tsx_shader_pending => "tsx.shader.pending",
    tsx_shader_shadercomposition => "tsx.shader.shaderComposition",
    tsx_shader_shadercomposition_amount => "tsx.shader.shaderComposition.amount",
    tsx_shader_shadercomposition_controls => "tsx.shader.shaderComposition.controls",
    tsx_shader_shadercomposition_controls_format => "tsx.shader.shaderComposition.controls.format",
    tsx_shader_shadercomposition_controls_label => "tsx.shader.shaderComposition.controls.label",
    tsx_shader_shadercomposition_controls_max => "tsx.shader.shaderComposition.controls.max",
    tsx_shader_shadercomposition_controls_min => "tsx.shader.shaderComposition.controls.min",
    tsx_shader_shadercomposition_controls_step => "tsx.shader.shaderComposition.controls.step",
    tsx_shader_shadercomposition_controls_toggle => "tsx.shader.shaderComposition.controls.toggle",
    tsx_shader_shadercomposition_defaults => "tsx.shader.shaderComposition.defaults",
    tsx_shader_shadercomposition_fadein => "tsx.shader.shaderComposition.fadeIn",
    tsx_shader_shadercomposition_fadeout => "tsx.shader.shaderComposition.fadeOut",
    tsx_shader_shadercomposition_params => "tsx.shader.shaderComposition.params",
    tsx_shader_shadercomposition_region => "tsx.shader.shaderComposition.region",
    tsx_shader_shadercomposition_source => "tsx.shader.shaderComposition.source",
    tsx_shader_shadercomposition_template => "tsx.shader.shaderComposition.template",
    tsx_shader_start => "tsx.shader.start",
    tsx_shader_transform => "tsx.shader.transform",
    tsx_shader_transform_flipx => "tsx.shader.transform.flipX",
    tsx_shader_transform_rotation => "tsx.shader.transform.rotation",
    tsx_shader_transform_scale => "tsx.shader.transform.scale",
    tsx_shader_transform_x => "tsx.shader.transform.x",
    tsx_shader_transform_y => "tsx.shader.transform.y",
    tsx_shader_transitionin => "tsx.shader.transitionIn",
    tsx_shader_transitionin_duration => "tsx.shader.transitionIn.duration",
    tsx_shader_transitionin_type => "tsx.shader.transitionIn.type",
    tsx_shader_transitionin_unknownattributes => "tsx.shader.transitionIn.unknownAttributes",
    tsx_shader_transitionout => "tsx.shader.transitionOut",
    tsx_shader_transitionout_duration => "tsx.shader.transitionOut.duration",
    tsx_shader_transitionout_type => "tsx.shader.transitionOut.type",
    tsx_shader_transitionout_unknownattributes => "tsx.shader.transitionOut.unknownAttributes",
    tsx_shader_unknownattributes => "tsx.shader.unknownAttributes",
    tsx_shader_zindex => "tsx.shader.zIndex",
    tsx_text => "tsx.text",
    tsx_text_backgroundcolor => "tsx.text.backgroundColor",
    tsx_text_backgroundopacity => "tsx.text.backgroundOpacity",
    tsx_text_backgroundpadding => "tsx.text.backgroundPadding",
    tsx_text_blendmode => "tsx.text.blendMode",
    tsx_text_borderradius => "tsx.text.borderRadius",
    tsx_text_captioncomposition => "tsx.text.captionComposition",
    tsx_text_captioncomposition_fallback => "tsx.text.captionComposition.fallback",
    tsx_text_captioncomposition_mode => "tsx.text.captionComposition.mode",
    tsx_text_color => "tsx.text.color",
    tsx_text_crop => "tsx.text.crop",
    tsx_text_crop_bottom => "tsx.text.crop.bottom",
    tsx_text_crop_left => "tsx.text.crop.left",
    tsx_text_crop_right => "tsx.text.crop.right",
    tsx_text_crop_top => "tsx.text.crop.top",
    tsx_text_effects => "tsx.text.effects",
    tsx_text_effects_id => "tsx.text.effects.id",
    tsx_text_effects_type => "tsx.text.effects.type",
    tsx_text_effects_unknownattributes => "tsx.text.effects.unknownAttributes",
    tsx_text_end => "tsx.text.end",
    tsx_text_fontfamily => "tsx.text.fontFamily",
    tsx_text_fontsize => "tsx.text.fontSize",
    tsx_text_fontstyle => "tsx.text.fontStyle",
    tsx_text_fontweight => "tsx.text.fontWeight",
    tsx_text_gaussianblur => "tsx.text.gaussianBlur",
    tsx_text_hidden => "tsx.text.hidden",
    tsx_text_id => "tsx.text.id",
    tsx_text_in => "tsx.text.in",
    tsx_text_keyframetracks => "tsx.text.keyframeTracks",
    tsx_text_keyframetracks_easing => "tsx.text.keyframeTracks.easing",
    tsx_text_keyframetracks_keyframes => "tsx.text.keyframeTracks.keyframes",
    tsx_text_keyframetracks_keyframes_time => "tsx.text.keyframeTracks.keyframes.time",
    tsx_text_keyframetracks_keyframes_value => "tsx.text.keyframeTracks.keyframes.value",
    tsx_text_keyframetracks_property => "tsx.text.keyframeTracks.property",
    tsx_text_letterspacing => "tsx.text.letterSpacing",
    tsx_text_lineheight => "tsx.text.lineHeight",
    tsx_text_name => "tsx.text.name",
    tsx_text_opacity => "tsx.text.opacity",
    tsx_text_out => "tsx.text.out",
    tsx_text_pending => "tsx.text.pending",
    tsx_text_shadowblur => "tsx.text.shadowBlur",
    tsx_text_shadowcolor => "tsx.text.shadowColor",
    tsx_text_shadowoffsetx => "tsx.text.shadowOffsetX",
    tsx_text_shadowoffsety => "tsx.text.shadowOffsetY",
    tsx_text_start => "tsx.text.start",
    tsx_text_strokecolor => "tsx.text.strokeColor",
    tsx_text_strokewidth => "tsx.text.strokeWidth",
    tsx_text_textalign => "tsx.text.textAlign",
    tsx_text_textanimation => "tsx.text.textAnimation",
    tsx_text_textanimation_preset => "tsx.text.textAnimation.preset",
    tsx_text_textanimation_unknownattributes => "tsx.text.textAnimation.unknownAttributes",
    tsx_text_textcontent => "tsx.text.textContent",
    tsx_text_transform => "tsx.text.transform",
    tsx_text_transform_flipx => "tsx.text.transform.flipX",
    tsx_text_transform_rotation => "tsx.text.transform.rotation",
    tsx_text_transform_scale => "tsx.text.transform.scale",
    tsx_text_transform_x => "tsx.text.transform.x",
    tsx_text_transform_y => "tsx.text.transform.y",
    tsx_text_transitionin => "tsx.text.transitionIn",
    tsx_text_transitionin_duration => "tsx.text.transitionIn.duration",
    tsx_text_transitionin_type => "tsx.text.transitionIn.type",
    tsx_text_transitionin_unknownattributes => "tsx.text.transitionIn.unknownAttributes",
    tsx_text_transitionout => "tsx.text.transitionOut",
    tsx_text_transitionout_duration => "tsx.text.transitionOut.duration",
    tsx_text_transitionout_type => "tsx.text.transitionOut.type",
    tsx_text_transitionout_unknownattributes => "tsx.text.transitionOut.unknownAttributes",
    tsx_text_unknownattributes => "tsx.text.unknownAttributes",
    tsx_text_zindex => "tsx.text.zIndex",
    tsx_timeline => "tsx.timeline",
    tsx_timeline_aspect => "tsx.timeline.aspect",
    tsx_timeline_children => "tsx.timeline.children",
    tsx_track => "tsx.track",
    tsx_track_children => "tsx.track.children",
    tsx_track_id => "tsx.track.id",
    tsx_track_kind => "tsx.track.kind",
    tsx_track_kind_layout => "tsx.track.kind.layout",
    tsx_track_locked => "tsx.track.locked",
    tsx_track_muted => "tsx.track.muted",
    tsx_track_name => "tsx.track.name",
    tsx_track_unknownattributes => "tsx.track.unknownAttributes",
    tsx_track_visible => "tsx.track.visible",
}

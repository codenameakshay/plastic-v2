#[path = "../../../parity/contracts/support.rs"]
mod support;

use plastic_core::model::{Content, Project};
use serde_json::json;
use std::fs;
use support::{Fixture, passed};

#[test]
fn bundle_import_reports_detached_track_references_before_writing() {
    let f = Fixture::new();
    fs::create_dir(f.path("detached.bundle")).unwrap();
    let mut input = json!({
        "format": plastic_core::format_ids::BUNDLE_FORMAT, "version": 1, "media": [],
        "project": {
            "id": "foreign", "name": "Foreign edit", "aspectRatio": "16:9", "media": [],
            "tracks": [{"id": "captions", "name": "Captions", "type": "caption", "order": 0}],
            "timelineItems": [
                {"id": "attached", "trackId": "captions", "type": "caption",
                 "startTime": 0, "endTime": 1, "captionText": "Still attached"},
                {"id": "orphan-caption", "trackId": "former-titles", "type": "caption",
                 "startTime": 1, "endTime": 2, "captionText": "Detached"},
                {"id": "orphan-camera", "trackId": "former-video", "type": "video",
                 "startTime": 2, "endTime": 3, "mediaItemId": "also-missing"},
                {"id": "unassigned", "trackId": null, "type": "caption",
                 "startTime": 3, "endTime": 4, "captionText": "No track assigned"}
            ]
        }
    });
    let relative = "detached.bundle/project.json";
    f.write(relative, &input.to_string());
    let args = ["import", "detached.bundle", "--out", "imported.plastic"];
    let rejected = f.output(&args, None);
    assert!(!rejected.status.success());
    let err = String::from_utf8(rejected.stderr).unwrap();
    for (item, track) in [
        ("orphan-caption", "former-titles"),
        ("orphan-camera", "former-video"),
    ] {
        assert!(
            err.lines().any(|line| line.contains(item)
                && line.contains(track)
                && line.contains("missing track")),
            "{err}"
        );
    }
    assert!(
        err.lines()
            .any(|line| line.contains("unassigned") && line.contains("trackId")),
        "{err}"
    );
    assert!(!err.contains("item attached:"), "{err}");
    assert!(!f.path("imported.plastic").exists());
    assert_eq!(
        fs::read_to_string(f.path(relative)).unwrap(),
        input.to_string()
    );

    input["project"]["timelineItems"]
        .as_array_mut()
        .unwrap()
        .truncate(1);
    input["project"]["timelineItems"][0]["endTime"] = json!(0);
    f.write(relative, &input.to_string());
    let invalid = f.output(&args, None);
    assert!(!invalid.status.success());
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("item attached: bad span"));
    assert!(!f.path("imported.plastic").exists());

    input["project"]["timelineItems"][0]["endTime"] = json!(1);
    f.write(relative, &input.to_string());
    f.write("occupied.plastic/keep.txt", "existing files stay unchanged");
    let occupied = f.output(
        &["import", "detached.bundle", "--out", "occupied.plastic"],
        None,
    );
    assert!(!occupied.status.success());
    assert_eq!(
        fs::read_to_string(f.path("occupied.plastic/keep.txt")).unwrap(),
        "existing files stay unchanged"
    );
    assert_eq!(fs::read_dir(f.path("occupied.plastic")).unwrap().count(), 1);
    passed(f.output(&args, None));
    let p = Project::load(&f.path("imported.plastic")).unwrap();
    assert_eq!(p.tracks[0].items[0].id, "attached");
}

#[test]
fn premiere_import_preserves_independent_cuts_and_converts_both_blurs() {
    let f = Fixture::new();
    let fixture = include_str!("fixtures/premiere-linked-edit.xml");
    // Second picture cut from the same source, with a distinct effect chain.
    let xml = fixture.replace(
        "<Name>Main Edit</Name><TrackGroups>",
        r#"<Name>Main Edit</Name><PersistentGroupContainer><LinkContainer><Links><Link ObjectRef="60"/></Links></LinkContainer></PersistentGroupContainer><TrackGroups>"#,
    ).replace(
        r#"<TrackItem ObjectRef="3"/><TrackItem ObjectRef="55"/>"#,
        r#"<TrackItem ObjectRef="3"/><TrackItem ObjectRef="40"/><TrackItem ObjectRef="55"/>"#,
    ).replace(
        r#"<Component ObjectRef="11"/><Component ObjectRef="12"/>"#,
        r#"<Component ObjectRef="11"/><Component ObjectRef="12"/><Component ObjectRef="42"/><Component ObjectRef="47"/><Component ObjectRef="51"/>"#,
    ).replace(
        r#"<VideoStream ObjectID="24"><FrameRect>0,0,1920,1080</FrameRect>"#,
        r#"<VideoStream ObjectID="24"><FrameRect>0,0,3840,2160</FrameRect>"#,
    ).replace("</PremiereData>", r#"
<VideoClipTrackItem ObjectID="40"><ClipTrackItem>
  <TrackItem><Start>1016064000000</Start><End>1778112000000</End></TrackItem>
  <SubClip ObjectRef="53"/><ComponentOwner><Components ObjectRef="41"/></ComponentOwner><HeadTransition ObjectRef="46"/>
</ClipTrackItem></VideoClipTrackItem>
<SubClip ObjectID="53"><Name>Scaled picture</Name><Clip ObjectRef="54"/></SubClip>
<VideoClip ObjectID="54"><ScaleToFrameSize>true</ScaleToFrameSize><Clip><Source ObjectRef="21"/><InPoint>508032000000</InPoint><OutPoint>1270080000000</OutPoint></Clip></VideoClip>
<VideoComponentChain ObjectID="41"><ComponentChain><Components><Component ObjectRef="44"/></Components></ComponentChain></VideoComponentChain>
<VideoFilterComponent ObjectID="42"><FilterMatchName>AE.ADBE Gaussian Blur 2</FilterMatchName><Component><Params><Param ObjectRef="43"/></Params></Component></VideoFilterComponent>
<VideoComponentParam ObjectID="43"><Name>Blurriness</Name><ParameterID>1</ParameterID><StartKeyframe>0,64</StartKeyframe><Keyframes>508032000000,64,0;1016064000000,128,4;1206576000000,32,0</Keyframes></VideoComponentParam>
<VideoFilterComponent ObjectID="44"><MatchName>AE.Impact_Blur_FX</MatchName><Component><Params><Param ObjectRef="45"/></Params></Component></VideoFilterComponent>
<VideoComponentParam ObjectID="45"><Name>Amount</Name><ParameterID>3</ParameterID><CurrentValue>8</CurrentValue></VideoComponentParam>
<VideoTransitionTrackItem ObjectID="46"><TransitionTrackItem><TrackItem><Start>1016064000000</Start><End>1143072000000</End></TrackItem><MatchName>AE.AE_Impact_Dissolve</MatchName></TransitionTrackItem></VideoTransitionTrackItem>
<VideoFilterComponent ObjectID="47"><MatchName>AE.ADBE Motion</MatchName><Component><Params><Param ObjectRef="48"/><Param ObjectRef="49"/><Param ObjectRef="50"/></Params></Component></VideoFilterComponent>
<VideoComponentParam ObjectID="48"><Name>Scale</Name><ParameterID>2</ParameterID><CurrentValue>50</CurrentValue></VideoComponentParam>
<VideoComponentParam ObjectID="49"><Name>Position</Name><ParameterID>1</ParameterID><CurrentValue>0.625:0.25</CurrentValue></VideoComponentParam>
<VideoComponentParam ObjectID="50"><Name>Rotation</Name><ParameterID>5</ParameterID><CurrentValue>15</CurrentValue></VideoComponentParam>
<VideoFilterComponent ObjectID="51"><MatchName>AE.ADBE Opacity</MatchName><Component><Params><Param ObjectRef="52"/></Params></Component></VideoFilterComponent>
<VideoComponentParam ObjectID="52"><Name>Opacity</Name><ParameterID>1</ParameterID><CurrentValue>75</CurrentValue></VideoComponentParam>
<Link ObjectID="60"><TrackItemGroup><TrackItems><TrackItem ObjectRef="3"/><TrackItem ObjectRef="4"/></TrackItems></TrackItemGroup></Link>
</PremiereData>"#);
    f.write("edit.prproj", &xml);
    fs::create_dir(f.path("media")).unwrap();
    fs::copy(f.path("clip.mp4"), f.path("media/linked.mov")).unwrap();
    let out = f.json(&[
        "project",
        "import-premiere",
        "edit.prproj",
        "--out",
        "imported.plastic",
    ]);
    assert_eq!(out["items"], 3, "{out}");
    let issues = out["issues"].as_array().unwrap();
    assert!(issues.iter().any(|issue| {
        issue["detail"]
            .as_str()
            .unwrap()
            .contains("AE.ADBE Unported")
    }));
    assert!(
        issues.iter().all(|issue| !issue["detail"]
            .as_str()
            .unwrap()
            .to_lowercase()
            .contains("blur")),
        "{out}"
    );
    let p = Project::load(&f.path("imported.plastic")).unwrap();
    let [adobe, impact] = p.tracks[0].items.as_slice() else {
        panic!("{p:?}")
    };
    let [dialogue] = p.tracks[2].items.as_slice() else {
        panic!("{p:?}")
    };
    assert_eq!((adobe.start.secs(), adobe.end.secs()), (1.0, 4.0));
    assert_eq!((impact.start.secs(), impact.end.secs()), (4.0, 7.0));
    assert_eq!((dialogue.start.secs(), dialogue.end.secs()), (0.5, 4.5));
    for (item, blur, dissolve) in [(adobe, 10.0, 0.25), (impact, 7.125, 0.5)] {
        let Content::Video {
            look,
            src_in,
            speed,
            media,
            audio: None,
            ..
        } = &item.content
        else {
            panic!("{item:?}")
        };
        assert!((look.blur - blur).abs() < 0.001, "{look:?}");
        assert_eq!(
            (src_in.secs(), speed.source_end.unwrap().secs()),
            (2.0, 5.0)
        );
        let transition = look.transition_in.as_ref().unwrap();
        assert_eq!(
            (
                transition.preset.as_str(),
                transition.duration.unwrap().secs()
            ),
            ("dissolve", dissolve)
        );
        assert_eq!(p.media[media].path, f.path("media/linked.mov"));
    }
    let Content::Video { look, .. } = &adobe.content else {
        unreachable!()
    };
    assert_eq!(
        (
            look.transform.scale,
            look.transform.x,
            look.transform.y,
            look.transform.rotation
        ),
        (1.0, 240.0, -270.0, 15.0)
    );
    assert_eq!(look.opacity, 0.75);
    assert_eq!((look.crop.left, look.crop.top), (12.5, 5.0));
    for (millis, expected) in [
        (0, 10.0),
        (1000, 15.0),
        (2000, 20.0),
        (2500, 20.0),
        (2750, 5.0),
    ] {
        let actual =
            plastic_core::motion::animate(look, plastic_core::time::Time::from_millis(millis)).blur;
        assert!(
            (actual - expected).abs() < 0.001,
            "blur at clip +{millis} ms: {actual}"
        );
    }
    let Content::Audio {
        media,
        src_in,
        speed,
        gain,
    } = &dialogue.content
    else {
        panic!("{dialogue:?}")
    };
    assert_eq!(p.media[media].path, f.path("media/linked.mov"));
    assert_eq!(
        (src_in.secs(), speed.source_end.unwrap().secs(), gain.volume),
        (1.5, 5.5, 80)
    );
    assert_eq!(
        (gain.fade_in.unwrap().secs(), gain.fade_out.unwrap().secs()),
        (0.25, 0.5)
    );
    assert_eq!(fs::read_to_string(f.path("edit.prproj")).unwrap(), xml);
}

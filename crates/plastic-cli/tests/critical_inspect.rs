#[path = "../../../parity/contracts/support.rs"]
mod support;

use plastic_core::model::{ColorWork, Content, Project, ProjectFile, TrackKind};
use serde_json::Value;
use std::fs;
use support::Fixture;

fn apply(f: &Fixture, tsx: &str) {
    f.write("verify.tsx", tsx);
    let result = f.json(&["source", "apply", "$project", "verify.tsx"]);
    assert_eq!(result["applied"], true, "{result}");
}

fn findings(f: &Fixture) -> Vec<Value> {
    let file = f.project.join("project.json");
    let before = fs::read(&file).unwrap();
    let report = f.json(&["verify", "$project"]);
    assert_eq!(report["ok"], true);
    assert_eq!(fs::read(&file).unwrap(), before);
    report["findings"].as_array().unwrap().clone()
}

fn with_message<'a>(rows: &'a [Value], pattern: &str) -> Vec<&'a Value> {
    rows.iter().filter(|row| row["message"].as_str().unwrap().contains(pattern)).collect()
}

#[test]
fn verify_names_music_gaps_and_keeps_dialogue_and_muted_music_separate() {
    let f = Fixture::new();
    let timeline = r#"<timeline aspect="16:9">
        <track id="main"><clip id="first" src="source" start={0} end={3} /><clip id="second" src="source" start={3} end={6} /></track>
        <track id="narration" name="Voice" kind="audio">
            <audio id="voice1" src="source" start={0} end={3} />
            <audio id="voice2" src="source" start={3} end={6} />
        </track>
        <track id="bed" name="Background Music" kind="audio">
            <audio id="music1" src="source" start={0} end={1} />
            <audio id="music2" src="source" start={4} end={6} />
        </track>
        <track id="muted" name="Music (alt)" kind="audio" muted={true}>
            <audio id="muted_music" src="source" start={1} end={4} />
        </track>
    </timeline>"#;
    apply(&f, timeline);
    let rows = findings(&f);
    let gaps = with_message(&rows, "music does not cover the picture");
    assert_eq!(gaps.len(), 1, "{rows:?}");
    assert_eq!(gaps[0]["message"], "music does not cover the picture from 1.000s to 4.000s");
    assert_eq!(gaps[0]["severity"], "warning");

    apply(&f, &timeline.replace("muted={true}", "muted={false}"));
    assert!(with_message(&findings(&f), "music does not cover the picture").is_empty());
    apply(&f, &timeline.replace("Background Music", "Ambience").replace("Music (alt)", "Alt"));
    assert!(with_message(&findings(&f), "music does not cover the picture").is_empty());
}

#[test]
fn verify_only_warns_for_broll_covered_by_opaque_main_across_the_whole_clip() {
    let f = Fixture::new();
    let timeline = r#"<timeline aspect="16:9">
        <track id="main" name="Main">
            <clip id="first" src="source" start={0} end={1.5} />
            <clip id="second" src="source" start={1.5} end={3} />
            <clip id="small" src="source" start={3} end={4} transform={{scale:0.5}} />
            <clip id="faded" src="source" start={4} end={5} opacity={0.5} />
        </track>
        <track id="cutaways" name="B-roll">
            <clip id="covered" src="source" start={1} end={2} />
            <clip id="high-z" src="source" start={0} end={1} zIndex={2} />
            <clip id="visible-tail" src="source" start={2.5} end={3.5} />
            <clip id="through-fade" src="source" start={4} end={4.5} />
        </track>
    </timeline>"#;
    apply(&f, timeline);
    let rows = findings(&f);
    let hidden = with_message(&rows, "hidden behind main video");
    assert_eq!(hidden.iter().map(|row| row["item"].as_str().unwrap()).collect::<Vec<_>>(), ["covered"], "{rows:?}");
    assert_eq!(hidden[0]["severity"], "warning");
    apply(&f, &timeline.replace(r#"name="Main""#, r#"name="Main" visible={false}"#));
    assert!(with_message(&findings(&f), "hidden behind main video").is_empty());
}

#[test]
fn verify_keeps_synchronized_camera_and_screen_cuts_out_of_broll_findings() {
    let f = Fixture::new();
    apply(&f, r#"<timeline aspect="16:9">
        <track id="camera" name="Camera">
            <clip id="cam1" src="source" start={0} end={1.5} />
            <clip id="cam2" src="source" start={1.5} end={3} transform={{scale:0.5}} />
        </track>
        <track id="screen" name="Screen">
            <clip id="screen1" src="source" start={0} end={1.5} />
            <clip id="screen2" src="source" start={1.5} end={3} />
        </track>
        <track id="cutaways" name="B-roll">
            <clip id="cutaway" src="source" start={0.25} end={1.25} />
        </track>
    </timeline>"#);
    let rows = findings(&f);
    assert_eq!(with_message(&rows, "hidden behind main video").iter().map(|row| row["item"].as_str().unwrap()).collect::<Vec<_>>(), ["cutaway"], "{rows:?}");
}

#[test]
fn verify_does_not_choose_a_named_broll_track_as_main_because_it_has_more_cuts() {
    let f = Fixture::new();
    apply(&f, r#"<timeline aspect="16:9">
        <track id="camera" name="Camera"><clip id="main" src="source" start={0} end={3} /></track>
        <track id="cutaways" name="B-roll">
            <clip id="cutaway1" src="source" start={0.25} end={1.25} />
            <clip id="cutaway2" src="source" start={1.5} end={2.5} />
        </track>
    </timeline>"#);
    let rows = findings(&f);
    assert_eq!(with_message(&rows, "hidden behind main video").iter().map(|row| row["item"].as_str().unwrap()).collect::<Vec<_>>(),
        ["cutaway1", "cutaway2"], "{rows:?}");
}

#[test]
fn verify_reports_short_interior_music_gaps() {
    let f = Fixture::new();
    apply(&f, r#"<timeline aspect="16:9">
        <track id="main"><clip id="picture" src="source" start={0} end={3} /></track>
        <track id="music" kind="audio">
            <audio id="bed1" src="source" start={0} end={1} />
            <audio id="bed2" src="source" start={2} end={3} />
        </track>
    </timeline>"#);
    let rows = findings(&f);
    assert_eq!(with_message(&rows, "music does not cover the picture").iter().map(|row| row["message"].as_str().unwrap()).collect::<Vec<_>>(),
        ["music does not cover the picture from 1.000s to 2.000s"], "{rows:?}");
}

#[test]
fn verify_distinguishes_clipped_in_frame_and_unplayed_captions() {
    let f = Fixture::new();
    apply(&f, r#"<timeline aspect="16:9">
        <track id="captions" kind="caption">
            <caption id="inside" start={0} end={0.5} captionText="Words" captionPosition="center" transform={{x:0}} />
            <caption id="edge" start={0.5} end={1} captionText="Clipped words" captionPosition="center" transform={{x:78}} />
            <caption id="outside" start={1} end={1.5} captionText="Outside" captionPosition="center" transform={{x:5000}} />
            <caption id="unplayed" start={1.5} end={2} captionPosition="center" transform={{x:5000}}
                captionSegments={[{text:"Never played",startTime:2.1,endTime:2.5,wordTimings:[]}]} />
        </track>
        <track id="main"><clip id="picture" src="source" start={0} end={3} /></track>
    </timeline>"#);
    let rows = findings(&f);
    let placement = with_message(&rows, "the canvas");
    assert_eq!(placement.iter().map(|row| row["message"].as_str().unwrap()).collect::<Vec<_>>(), [
        "caption edge extends beyond the canvas", "caption outside is outside the canvas",
    ], "{rows:?}");
}

#[test]
fn verify_checks_spotlight_words_when_the_caption_midpoint_is_silent() {
    let f = Fixture::new();
    apply(&f, r#"<timeline aspect="16:9">
        <track id="captions" kind="caption">
            <caption id="spot" start={0} end={3} captionText="First last" captionPresetId="spotlight" captionPosition="center"
                transform={{x:5000}} captionWordTimings={[{word:"First",start:0.1,end:0.4},{word:"last",start:2.6,end:2.9}]} />
        </track>
        <track id="main"><clip id="picture" src="source" start={0} end={3} /></track>
    </timeline>"#);
    let rows = findings(&f);
    assert_eq!(with_message(&rows, "outside the canvas").iter().map(|row| row["item"].as_str().unwrap()).collect::<Vec<_>>(),
        ["spot"], "{rows:?}");
}

#[test]
fn verify_finds_screen_space_text_collision_and_legibility_not_just_time_overlap() {
    let f = Fixture::new();
    apply(&f, r#"<timeline aspect="16:9">
        <track id="titles">
            <text id="center" start={0} end={1} textContent="Center title" fontSize={72} />
            <text id="tiny" start={1} end={2} textContent="Tiny" fontSize={10} />
            <text id="later" start={2} end={3} textContent="Later" fontSize={72} />
        </track>
        <track id="other">
            <text id="colliding" start={0.25} end={0.75} textContent="Cover title" fontSize={72} />
            <text id="away" start={0} end={1} textContent="Away" fontSize={72} transform={{y:240}} />
            <text id="invisible" start={0} end={1} textContent="Invisible" fontSize={72} opacity={0} />
        </track>
        <track id="main"><clip id="picture" src="source" start={0} end={3} /></track>
    </timeline>"#);
    let rows = findings(&f);
    let collisions = with_message(&rows, "collides with");
    assert_eq!(collisions.len(), 1, "{rows:?}");
    assert_eq!(collisions[0]["item"], "colliding");
    assert!(collisions[0]["message"].as_str().unwrap().contains("center in the canvas from 0.250s to 0.750s"));
    let legibility = with_message(&rows, "legibility floor");
    assert_eq!(legibility.len(), 1, "{rows:?}");
    assert_eq!(legibility[0]["item"], "tiny");
}

#[test]
fn verify_compares_moving_titles_at_the_same_time() {
    let f = Fixture::new();
    let timeline = r#"<timeline aspect="16:9">
        <track id="first">
            <text id="moving" start={0} end={3} textContent="Center title" fontSize={72}
                keyframeTracks={[{property:"x",keyframes:[{time:0,value:0},{time:1.5,value:0},{time:2,value:650}]}]} />
        </track>
        <track id="other"><text id="later" start={2} end={3} textContent="Cover title" fontSize={72} /></track>
        <track id="main"><clip id="picture" src="source" start={0} end={3} /></track>
    </timeline>"#;
    apply(&f, timeline);
    assert!(with_message(&findings(&f), "collides with").is_empty());
    apply(&f, &timeline.replace("value:650", "value:0"));
    assert_eq!(with_message(&findings(&f), "collides with").len(), 1);
}

#[test]
fn verify_rejects_adjustments_on_picture_tracks_without_rejecting_clip_grades() {
    let f = Fixture::new();
    apply(&f, r#"<timeline aspect="16:9">
        <track id="grade" name="Grades" kind="adjustment">
            <adjustment id="global" start={0} end={3} colorGrading={{exposure:0.1}} />
        </track>
        <track id="main" name="Picture">
            <clip id="local" src="source" start={0} end={3} colorGrading={{exposure:0.05}} />
        </track>
    </timeline>"#);
    findings(&f);
    let mut project = Project::load(&f.project).unwrap();
    assert!(matches!(&project.tracks[0].items[0].content, Content::Adjustment { grade, .. } if **grade != ColorWork::default()));
    assert_eq!(project.tracks[1].kind, TrackKind::Video);
    let misplaced = project.tracks[0].items.pop().unwrap();
    project.tracks[1].items.push(misplaced);
    let file = ProjectFile::new(project);
    // Build a malformed saved fixture, not through the writer which already refuses it.
    let bytes = serde_json::to_vec(&file).unwrap();
    fs::write(f.project.join("project.json"), &bytes).unwrap();
    let output = f.output(&["--json", "verify", "$project"], None);
    assert_eq!(output.status.code(), Some(1));
    let error = String::from_utf8(output.stderr).unwrap();
    assert!(error.contains("item global: wrong kind for track Picture"), "{error}");
    assert_eq!(fs::read(f.project.join("project.json")).unwrap(), bytes);
}

#[test]
fn deleting_inline_text_cannot_leave_a_virtual_media_row() {
    let f = Fixture::new();
    let timeline = r#"<timeline aspect="16:9">
        <track id="titles"><text id="title" start={0} end={1} textContent="Title" fontSize={72} /></track>
        <track id="main"><clip id="picture" src="source" start={0} end={3} /></track>
    </timeline>"#;
    apply(&f, timeline);
    let before = f.source();
    assert_eq!(before["project"]["tracks"][0]["items"][0]["type"], "text");
    assert!(!before["project"]["tracks"][0]["items"][0].as_object().unwrap().contains_key("media"));
    let media = &before["project"]["media"];
    assert_eq!(media.as_object().unwrap().len(), 1);
    apply(&f, &timeline.replace(r#"<text id="title" start={0} end={1} textContent="Title" fontSize={72} />"#, ""));
    let after = f.source();
    assert_eq!(after["project"]["media"], *media);
    assert!(after["project"]["tracks"][0]["items"].as_array().unwrap().is_empty());
    assert!(with_message(&findings(&f), "not used by any item").is_empty());
}

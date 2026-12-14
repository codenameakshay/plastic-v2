//! `plastic mattes` stays inside the graphic's time range and shares tracks; `plastic cutout` can place its copy.
#[path = "../../../parity/contracts/support.rs"]
mod support;

use plastic_core::{model::{Project, Track, TrackKind}, tsx};
use serde_json::Value;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::Command;
use support::{Fixture, parse_json, passed, run};

/// A project with four 1 s clips back to back on `footage` and a behind-subject graphic over 0.5..3.5.
fn setup(f: &Fixture) -> std::ffi::OsString {
    let cli = f.command();
    passed(run(Command::new("ffmpeg")
        .envs(cli.get_envs().filter_map(|(k, v)| v.map(|v| (k, v))))
        .args(["-nostdin", "-v", "error", "-f", "lavfi", "-i", "color=0x234567:s=320x180:r=12:d=4", "-threads", "1", "-pix_fmt", "yuv420p"])
        .arg(f.path("interview.mp4")), None));
    let base: Project = serde_json::from_value(serde_json::json!({
        "id": "rr1", "name": "Reel", "canvas": {"width": 320, "height": 180, "fps": 24, "sample_rate": 48000},
        "media": {"interview": {"name": "Interview", "path": f.path("interview.mp4"), "type": "video",
            "width": 320, "height": 180, "duration": "4s", "has_audio": false}},
        "tracks": []
    })).unwrap();
    let applied = tsx::apply(None, &base, r#"<timeline>
        <track id="graphics"><code id="graphic" start={0.5} end={3.5}
          captionComposition={{mode:"behind-subject",fallback:"front"}}
          codeComposition={{width:320,height:180,source:"export default function G({width}) { return <div style={{width}}>x</div>; }"}} /></track>
        <track id="footage">
          <clip id="a" src="interview" start={0} end={1} srcIn={0} />
          <clip id="b" src="interview" start={1} end={2} srcIn={1} />
          <clip id="c" src="interview" start={2} end={3} srcIn={2} />
          <clip id="d" src="interview" start={3} end={4} srcIn={3} />
        </track></timeline>"#, &f.project, false).unwrap().project;
    applied.save(&f.project).unwrap();
    let mask: Vec<u8> = (0..320 * 180).map(|i| if i % 320 < 160 { 255 } else { 0 }).collect();
    fs::write(f.path("home/mask.gray"), mask).unwrap();
    for (file, script) in [
        ("bin/swiftc", "#!/bin/bash\nset -euo pipefail\nfor output do :; done\n/bin/cp \"$HOME/fixture-vision\" \"$output\"\n"),
        ("home/fixture-vision", "#!/bin/bash\nset -euo pipefail\nframes=$(/usr/bin/awk -v from=\"$2\" -v to=\"$3\" 'BEGIN { print int((to-from)*12+0.5) }')\nprintf 'first %s frames %s\\n' \"$2\" \"$frames\" >&2\nfor ((i=0; i<frames; i++)); do /bin/cat \"$HOME/mask.gray\"; done\n"),
    ] {
        f.write(file, script);
        fs::set_permissions(f.path(file), fs::Permissions::from_mode(0o755)).unwrap();
    }
    std::env::join_paths(std::iter::once(f.path("bin")).chain(std::env::split_paths(&std::env::var_os("PATH").unwrap()))).unwrap()
}

fn plastic(f: &Fixture, path: &std::ffi::OsString, args: &[&str]) -> std::process::Output {
    let mut cmd = f.command();
    cmd.env("PATH", path).arg("--json").args(args.iter().map(|a| f.expand(a)));
    run(&mut cmd, None)
}

type Items = Vec<(String, f64, f64)>;

fn cutout_tracks(f: &Fixture) -> Vec<(String, Items)> {
    let p = Project::load(&f.project).unwrap();
    p.tracks.iter().filter(|t| t.name == "Cutout")
        .map(|t| (t.id.clone(), t.items.iter().map(|i| (i.id.clone(), i.start.secs(), i.end.secs())).collect())).collect()
}

#[test]
fn mattes_trim_to_the_graphic_and_share_one_track_per_source_track() {
    let f = Fixture::new();
    let path = setup(&f);
    let report = parse_json(&passed(plastic(&f, &path, &["mattes", "$project"])));
    assert_eq!(report["cutouts"].as_array().unwrap().len(), 4, "{report}");
    let tracks = cutout_tracks(&f);
    assert_eq!(tracks.len(), 1, "one Cutout track for the one source track: {tracks:?}");
    let spans: Vec<_> = tracks[0].1.iter().map(|(_, a, b)| (*a, *b)).collect();
    assert_eq!(spans, [(0.5, 1.0), (1.0, 2.0), (2.0, 3.0), (3.0, 3.5)]);
}

#[test]
fn mattes_range_limits_where_cutouts_are_made() {
    let f = Fixture::new();
    let path = setup(&f);
    let report = parse_json(&passed(plastic(&f, &path, &["mattes", "$project", "--range", "0.6,0.8", "--range", "2.25,2.5"])));
    assert_eq!(report["cutouts"].as_array().unwrap().len(), 2, "{report}");
    let tracks = cutout_tracks(&f);
    assert_eq!(tracks.len(), 1, "{tracks:?}");
    let spans: Vec<_> = tracks[0].1.iter().map(|(_, a, b)| (*a, *b)).collect();
    assert_eq!(spans, [(0.6, 0.8), (2.25, 2.5)]);
}

#[test]
fn cutout_track_places_the_copy_and_reports_the_matte() {
    let f = Fixture::new();
    let path = setup(&f);
    // `b` (1..2) goes onto the graphics track gap-free: 0.5..3.5 is taken, so use a new empty track via the first cutout.
    let first = parse_json(&passed(plastic(&f, &path, &["cutout", "$project", "a"])));
    let track = first["track"].as_str().unwrap().to_owned();
    assert!(first["item"].is_string() && first["matte"].is_string() && first["first"].is_number(), "{first}");
    assert_eq!(first["tsx"]["plastic"]["look"]["matte"]["media"], first["matte"], "{first}");
    let second = parse_json(&passed(plastic(&f, &path, &["cutout", "$project", "b", "--track", &track])));
    assert_eq!(second["track"], track.as_str(), "{second}");
    let tracks = cutout_tracks(&f);
    assert_eq!(tracks.len(), 1, "{tracks:?}");
    assert_eq!(tracks[0].1.len(), 2);
    // `a` again would overlap the first copy.
    let before = fs::read_to_string(f.project.join("timeline.json")).ok();
    let clash = plastic(&f, &path, &["cutout", "$project", "a", "--track", &track]);
    assert!(!clash.status.success());
    assert!(String::from_utf8_lossy(&clash.stderr).contains("overlap"), "{}", String::from_utf8_lossy(&clash.stderr));
    assert_eq!(before, fs::read_to_string(f.project.join("timeline.json")).ok());
}

#[test]
fn cutout_in_place_sets_the_matte_on_the_original() {
    let f = Fixture::new();
    let path = setup(&f);
    let report: Value = parse_json(&passed(plastic(&f, &path, &["cutout", "$project", "c", "--in-place"])));
    assert_eq!(report["item"], "c", "{report}");
    let p = Project::load(&f.project).unwrap();
    let tsx = f.tsx();
    assert!(tsx.contains(report["tsx"]["attribute"].as_str().unwrap()), "{report}\n{tsx}");
    assert!(cutout_tracks(&f).is_empty());
    let (ti, ii) = plastic_core::ops::find(&p, "c").unwrap();
    let plastic_core::model::Content::Video { look, .. } = &p.tracks[ti].items[ii].content else { panic!() };
    let id = report["matte"].as_str().unwrap();
    assert_eq!(look.matte.as_ref().unwrap().media, id);
    // The matte file must exist on disk, or the next render fails in ffprobe.
    let file = f.project.join("mattes").join(format!("{id}.mkv"));
    assert!(file.metadata().is_ok_and(|m| m.len() > 0), "missing matte {}", file.display());
    // And a render that reads it succeeds.
    passed(plastic(&f, &path, &["look", "$project", "--fresh", "--at", "2.5", "--out", "$dir/looks"]));
}

#[test]
fn mattes_coalesces_overlapping_and_duplicate_ranges() {
    {
        let f = Fixture::new();
        let path = setup(&f);
        let report = parse_json(&passed(plastic(&f, &path, &["mattes", "$project", "--range", "0.6,2.2", "--range", "1.5,2.8"])));
        assert_eq!(report["cutouts"].as_array().unwrap().len(), 3, "{report}");
        let tracks = cutout_tracks(&f);
        assert_eq!(tracks.len(), 1, "overlapping ranges must coalesce into one Cutout track: {tracks:?}");
        let spans: Vec<_> = tracks[0].1.iter().map(|(_, a, b)| (*a, *b)).collect();
        assert_eq!(spans, [(0.6, 1.0), (1.0, 2.0), (2.0, 2.8)]);
    }
    {
        let f = Fixture::new();
        let path = setup(&f);
        let report = parse_json(&passed(plastic(&f, &path, &["mattes", "$project", "--range", "1.1,1.8", "--range", "1.1,1.8"])));
        assert_eq!(report["cutouts"].as_array().unwrap().len(), 1, "{report}");
        let tracks = cutout_tracks(&f);
        assert_eq!(tracks.len(), 1, "duplicate ranges must coalesce into one Cutout track: {tracks:?}");
        let spans: Vec<_> = tracks[0].1.iter().map(|(_, a, b)| (*a, *b)).collect();
        assert_eq!(spans, [(1.1, 1.8)]);
    }
}

#[test]
fn cutout_in_place_rejects_locked_track_without_mutating_project() {
    let f = Fixture::new();
    let path = setup(&f);
    for (file, script) in [
        ("bin/swiftc", "#!/bin/bash\nset -euo pipefail\n: > \"$HOME/vision-invoked\"\nexit 1\n"),
        ("home/fixture-vision", "#!/bin/bash\nset -euo pipefail\n: > \"$HOME/vision-invoked\"\nexit 1\n"),
    ] {
        f.write(file, script);
        fs::set_permissions(f.path(file), fs::Permissions::from_mode(0o755)).unwrap();
    }
    let mut p = Project::load(&f.project).unwrap();
    p.tracks.iter_mut().find(|t| t.id == "footage").unwrap().locked = true;
    p.save(&f.project).unwrap();
    let before = fs::read(f.project.join("project.json")).unwrap();

    let out = plastic(&f, &path, &["cutout", "$project", "c", "--in-place"]);
    assert!(!out.status.success(), "in-place cutout on locked track must fail");
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("locked"), "{err}");
    assert!(!f.path("home/vision-invoked").exists(), "Vision must not run on a locked track");
    assert_eq!(fs::read(f.project.join("project.json")).unwrap(), before);
}

#[test]
fn cutout_track_rejects_incompatible_and_locked_tracks_before_vision() {
    let f = Fixture::new();
    let path = setup(&f);
    for (file, script) in [
        ("bin/swiftc", "#!/bin/bash\nset -euo pipefail\n: > \"$HOME/vision-invoked\"\nexit 1\n"),
        ("home/fixture-vision", "#!/bin/bash\nset -euo pipefail\n: > \"$HOME/vision-invoked\"\nexit 1\n"),
    ] {
        f.write(file, script);
        fs::set_permissions(f.path(file), fs::Permissions::from_mode(0o755)).unwrap();
    }
    let mut p = Project::load(&f.project).unwrap();
    p.tracks.push(Track {
        id: "audio".into(), name: "Audio".into(), kind: TrackKind::Audio,
        visible: true, muted: false, locked: false, solo: false,
        unsupported: Default::default(), items: vec![],
    });
    p.tracks.push(Track {
        id: "locked-v".into(), name: "Locked Video".into(), kind: TrackKind::Video,
        visible: true, muted: false, locked: true, solo: false,
        unsupported: Default::default(), items: vec![],
    });
    p.save(&f.project).unwrap();
    let before = fs::read(f.project.join("project.json")).unwrap();

    let audio = plastic(&f, &path, &["cutout", "$project", "a", "--track", "audio"]);
    assert!(!audio.status.success(), "audio track cannot hold video cutout");
    let audio_err = String::from_utf8_lossy(&audio.stderr);
    assert!(audio_err.contains("cannot hold this item"), "{audio_err}");
    assert!(!f.path("home/vision-invoked").exists(), "Vision must not run when target track rejects item kind");

    let locked = plastic(&f, &path, &["cutout", "$project", "a", "--track", "locked-v"]);
    assert!(!locked.status.success(), "locked track must reject cutout");
    let locked_err = String::from_utf8_lossy(&locked.stderr);
    assert!(locked_err.contains("locked"), "{locked_err}");
    assert!(!f.path("home/vision-invoked").exists(), "Vision must not run when target track is locked");
    assert_eq!(fs::read(f.project.join("project.json")).unwrap(), before);
}

#[test]
fn mattes_rejects_huge_range_without_panicking() {
    let f = Fixture::new();
    let path = setup(&f);
    let out = plastic(&f, &path, &["mattes", "$project", "--range", "0,1e15"]);
    assert!(!out.status.success(), "huge range must fail");
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("flicks") && !err.contains("panicked"), "{err}");
}

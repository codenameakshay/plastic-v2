use super::*;
use plastic_core::model::{Canvas, Content, Gain, Item, Look, Media, MediaKind, Track, TrackKind};
use std::collections::BTreeMap;

fn dir(name: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let d = std::env::temp_dir().join(format!("plastic-r10-{name}-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn ffmpeg(args: &[&str]) {
    let out = std::process::Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-y"]).args(args).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
}

fn base() -> Project {
    Project { id: "p".into(), name: "r10".into(), canvas: Canvas { width: 160, height: 90, fps: 30, sample_rate: 48_000 }, media: BTreeMap::new(), tracks: Vec::new(), provenance: None, markers: Default::default() }
}

fn item(id: &str, end_ms: i64, content: Content) -> Item {
    Item { id: id.into(), name: id.into(), start: Time::ZERO, end: Time::from_millis(end_ms), content, hidden: false, z_index: 0.0, unsupported: BTreeMap::new() }
}

fn track(id: &str, kind: TrackKind, items: Vec<Item>) -> Track {
    Track { unsupported: Default::default(), id: id.into(), name: id.into(), kind, visible: true, muted: false, items, locked: false, solo: false }
}

/// 1 s tone, 2 s silence, 1 s tone as the only audio of a 4 s project.
fn gap_project(d: &Path) -> Project {
    ffmpeg(&["-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000:duration=1", "-f", "lavfi", "-i", "anullsrc=r=48000:cl=mono:d=2", "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000:duration=1", "-filter_complex", "[0][1][2]concat=n=3:v=0:a=1", d.join("gap.wav").to_str().unwrap()]);
    let mut p = base();
    p.media.insert("gap".into(), Media { name: "gap.wav".into(), path: "gap.wav".into(), kind: MediaKind::Audio { duration: Time::from_millis(4000) } });
    p.tracks.push(track("a", TrackKind::Audio, vec![item("a", 4000, Content::Audio { media: "gap".into(), src_in: Time::ZERO, gain: Gain::UNITY, speed: Default::default() })]));
    p.save(d).unwrap();
    p
}

#[test]
fn audio_silence_reports_the_ranges_jumpcut_cuts() {
    let d = dir("silence");
    gap_project(&d);
    let jump = run(Cmd::Jumpcut(jumpcut::Options { project: d.clone(), silence_db: -38.0, min_silence: 0.35, pad: 0.1, retakes: false, fillers: false, words: None, snap_joins: false, allow_heal: false, dry_run: true })).unwrap();
    let said = run(Cmd::Audio { cmd: AudioCmd::Silence { project: d.clone(), media: "gap".into(), threshold: -38.0, min: 0.35 } }).unwrap();
    let by_file = run(Cmd::Audio { cmd: AudioCmd::Silence { project: d.clone(), media: d.join("gap.wav").to_string_lossy().into(), threshold: -38.0, min: 0.35 } }).unwrap();
    std::fs::remove_dir_all(&d).unwrap();
    let ranges = |v: &serde_json::Value, a: &str, b: &str| v.as_array().unwrap().iter().map(|r| (r[a].as_f64().unwrap(), r[b].as_f64().unwrap())).collect::<Vec<_>>();
    let (cuts, mine) = (ranges(&jump["cuts"], "from", "to"), ranges(&said["cuts"], "from", "to"));
    assert_eq!(cuts.len(), 1);
    assert_eq!(mine.len(), 1);
    assert!((cuts[0].0 - mine[0].0).abs() < 1e-3 && (cuts[0].1 - mine[0].1).abs() < 1e-3, "{cuts:?} vs {mine:?}");
    let raw = ranges(&said["silences"], "from", "to");
    assert!((0.98..1.02).contains(&raw[0].0) && (2.98..3.02).contains(&raw[0].1), "{raw:?}");
    assert_eq!(said["silences"], by_file["silences"]);
}

#[test]
fn audio_waveform_has_the_requested_size_and_draws_silence_flat() {
    let d = dir("waveform");
    gap_project(&d);
    let out = d.join("wave.png");
    run(Cmd::Audio { cmd: AudioCmd::Waveform { project: d.clone(), media: "gap".into(), out: Some(out.clone()), width: 400, height: 101, from: None, to: None } }).unwrap();
    let mut reader = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(&out).unwrap())).read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buf).unwrap();
    assert_eq!((info.width, info.height), (400, 101));
    let rows = |x: usize| (0..101).filter(|y| buf[(y * 400 + x) * 4..][..3] != buf[..3]).count();
    // Columns are 100 per second: 120..280 lie inside the 1 s..3 s silence.
    assert!((130..270).all(|x| rows(x) == 1), "silence is not one flat line");
    assert!(rows(50) > 5 && rows(350) > 5, "the tone columns are drawn");
    let sub = d.join("part.png");
    run(Cmd::Audio { cmd: AudioCmd::Waveform { project: d.clone(), media: "gap".into(), out: Some(sub), width: 50, height: 20, from: Some(1.5), to: Some(2.5) } }).unwrap();
    assert!(run(Cmd::Audio { cmd: AudioCmd::Waveform { project: d.clone(), media: "nope".into(), out: Some(d.join("x.png")), width: 5, height: 5, from: None, to: None } }).is_err());
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn transcript_export_cues_match_search_hits() {
    let d = dir("export");
    base().save(&d).unwrap();
    let words = [("So", 0.5, 0.7), ("the", 0.7, 0.9), ("plan", 0.9, 1.3), ("is", 1.3, 1.5), ("simple.", 1.5, 2.25), ("Next", 4.0, 4.4), ("up.", 4.4, 4.9)];
    let heard: Vec<_> = words.iter().map(|w| json!({ "text": w.0, "start": w.1, "end": w.2 })).collect();
    std::fs::write(d.join("transcript.json"), serde_json::to_vec(&heard).unwrap()).unwrap();
    let hit = run(Cmd::Search { project: d.clone(), phrase: "the plan".into() }).unwrap()["hits"][0].clone();
    let export = |format: &str, words: usize| {
        let out = d.join(format!("t.{format}"));
        run(Cmd::Transcript { cmd: TranscriptCmd::Export { project: d.clone(), format: format.into(), out: out.clone(), words } }).unwrap();
        std::fs::read_to_string(out).unwrap()
    };
    // Two words per cue: "So the" | "plan is" | "simple." | "Next up."
    let srt = export("srt", 2);
    assert_eq!(srt, "1\n00:00:00,500 --> 00:00:00,900\nSo the\n\n2\n00:00:00,900 --> 00:00:01,500\nplan is\n\n3\n00:00:01,500 --> 00:00:02,250\nsimple.\n\n4\n00:00:04,000 --> 00:00:04,900\nNext up.\n\n");
    assert_eq!(hit["start"], 0.7);
    assert!(srt.contains("00:00:00,900 -->") && hit["end"] == 1.3, "the cue boundary after 'the' is the search hit's");
    assert!(export("vtt", 2).starts_with("WEBVTT\n\n00:00:00.500 --> 00:00:00.900\nSo the"));
    assert_eq!(export("txt", 2), "So the\nplan is\nsimple.\nNext up.\n");
    assert!(run(Cmd::Transcript { cmd: TranscriptCmd::Export { project: d.clone(), format: "doc".into(), out: d.join("x"), words: 2 } }).is_err());
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn code_check_writes_a_sheet_and_fails_on_lint() {
    let d = dir("code");
    let (ok, bad, sheet) = (d.join("ok.tsx"), d.join("bad.tsx"), d.join("sheet.jpg"));
    std::fs::write(&ok, "export default function Graphic({ time, width, height }) { return <div style={{ width, height, background: `hsl(${time * 60}, 80%, 50%)` }} />; }").unwrap();
    std::fs::write(&bad, "export default function Graphic(_input) { return <div>{Math.random()}</div>; }").unwrap();
    let report = run(Cmd::Code { cmd: CodeCmd::Check { file: ok, duration: 2.0, width: 160, height: 90, fps: 30, frames: 6, at: vec![], sheet: Some(sheet.clone()), out: None, assets: vec![], no_render: false } }).unwrap();
    assert_eq!(report["ok"], true, "{report}");
    assert_eq!(report["frames"].as_array().unwrap().len(), 6);
    assert!(std::fs::metadata(&sheet).unwrap().len() > 0);
    let report = run(Cmd::Code { cmd: CodeCmd::Check { file: bad, duration: 2.0, width: 160, height: 90, fps: 30, frames: 6, at: vec![], sheet: Some(d.join("bad.jpg")), out: None, assets: vec![], no_render: false } }).unwrap();
    assert_eq!(report["ok"], false);
    assert!(report["findings"][0].as_str().unwrap().starts_with("[nondeterministic-random]"), "{report}");
    assert!(!d.join("bad.jpg").exists());
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn code_check_at_renders_exact_times_and_rejects_bad_ones() {
    let d = dir("codeat");
    let ok = d.join("ok.tsx");
    std::fs::write(&ok, "export default function Graphic({ time, width, height }) { return <div style={{ width, height, background: `hsl(${time * 60}, 80%, 50%)` }} />; }").unwrap();
    let check = |at: Vec<f64>| run(Cmd::Code { cmd: CodeCmd::Check { file: ok.clone(), duration: 2.0, width: 160, height: 90, fps: 30, frames: 6, at, sheet: Some(d.join("s.png")), out: None, assets: vec![], no_render: false } });
    let report = check(vec![0.5, 1.0, 1.9]).unwrap();
    let times: Vec<f64> = report["frames"].as_array().unwrap().iter().map(|f| f["at"].as_f64().unwrap()).collect();
    assert_eq!(times.len(), 3, "{report}");
    assert!((times[0] - 0.5).abs() < 0.04 && (times[1] - 1.0).abs() < 0.04 && (times[2] - 1.9).abs() < 0.04, "{times:?}");
    assert!(check(vec![2.5]).unwrap_err().to_string().contains("outside"));
    assert!(Cli::try_parse_from(["plastic", "code", "check", "g.tsx", "--at", "1,2", "--frames", "6"]).is_err());
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn code_check_gives_the_graphic_an_integer_frame_at_the_given_fps() {
    let d = dir("codeframe");
    let file = d.join("frame.tsx");
    std::fs::write(&file, "export default function Graphic({ frame, width, height }) { return <div style={{ width, height, background: frame < 10 ? 'red' : 'blue' }} />; }").unwrap();
    let report = run(Cmd::Code { cmd: CodeCmd::Check { file, duration: 2.0, width: 32, height: 18, fps: 24, frames: 6, at: vec![9.0 / 24.0, 10.0 / 24.0, 11.0 / 24.0], sheet: None, out: Some(d.join("frames")), assets: vec![], no_render: false } }).unwrap();
    assert_eq!(report["ok"], true, "{report}");
    let png = |i: usize| std::fs::read(report["frames"][i]["frame"].as_str().unwrap()).unwrap();
    assert_ne!(png(0), png(1), "frame 9 is red and frame 10 is blue: {report}");
    assert_eq!(png(1), png(2), "frames 10 and 11 are both blue: {report}");
    assert!(Cli::try_parse_from(["plastic", "code", "check", "g.tsx", "--fps", "24"]).is_ok());
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn code_check_rejects_invalid_fps_and_unrepresentable_duration() {
    let d = dir("codebad");
    let file = d.join("ok.tsx");
    std::fs::write(&file, "export default function Graphic({ width, height }) { return <div style={{ width, height, background: 'red' }} />; }").unwrap();
    for fps in [0, 29, 1_000_000_000] {
        let err = code_check::check(&file, 2.0, (32, 18), fps, None, &[]).unwrap_err();
        assert!(err.to_string().contains("--fps"), "fps {fps}: {err:#}");
    }
    let err = code_check::check(&file, 1e20, (32, 18), 30, None, &[]).unwrap_err();
    assert!(err.to_string().contains("flicks"), "duration 1e20: {err:#}");
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn code_check_preserves_distinct_frame_files_at_high_fps() {
    let d = dir("code2400");
    let file = d.join("frame.tsx");
    std::fs::write(&file, "export default function Graphic({ frame, width, height }) { return <div style={{ width, height, background: frame === 0 ? 'red' : 'blue' }} />; }").unwrap();
    let out_dir = d.join("frames");
    let at = [0.0, 1.0 / 2400.0];
    let report = code_check::check(&file, 1.0, (32, 18), 2400, Some((6, at.as_slice(), None, Some(out_dir.as_path()))), &[]).unwrap();
    assert_eq!(report["ok"], true, "{report}");
    let p0 = report["frames"][0]["frame"].as_str().unwrap();
    let p1 = report["frames"][1]["frame"].as_str().unwrap();
    assert_ne!(p0, p1, "high-fps samples must not collide on filename: {report}");
    assert_ne!(std::fs::read(p0).unwrap(), std::fs::read(p1).unwrap(), "frame 0 (red) and frame 1 (blue) must keep distinct pixels");
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn app_screenshot_needs_an_open_editor() {
    let d = dir("shot");
    base().save(&d).unwrap();
    let err = run(Cmd::App { cmd: AppCmd::Screenshot { project: Some(d.clone()), out: d.join("s.png") } }).unwrap_err();
    assert!(err.to_string().contains("not open"), "{err:#}");
    assert!(!d.join("s.png").exists());
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn render_and_preview_prepare_behind_subject_mattes_first() {
    let d = dir("mattes");
    ffmpeg(&["-f", "lavfi", "-i", "testsrc2=size=160x90:rate=30:duration=2", "-pix_fmt", "yuv420p", d.join("v.mp4").to_str().unwrap()]);
    let mut p = base();
    p.media.insert("v".into(), Media { name: "v.mp4".into(), path: "v.mp4".into(), kind: MediaKind::Video { width: 160, height: 90, duration: Time::from_millis(2000), has_audio: false } });
    p.media.insert("g".into(), Media { name: "g".into(), path: PathBuf::new(), kind: MediaKind::Code { source: "export default function Graphic({ width, height }) { return <div style={{ width, height, color: 'white', fontSize: 40 }}>hi</div>; }".into(), width: 160, height: 90, assets: Default::default() } });
    let mut title = item("title", 2000, Content::Code { media: "g".into(), src_in: Time::ZERO, look: Look::default() });
    title.unsupported.insert("captionComposition".into(), json!({ "mode": "behind-subject" }));
    p.tracks.push(track("titles", TrackKind::Video, vec![title]));
    p.tracks.push(track("video", TrackKind::Video, vec![item("clip", 2000, Content::Video { audio_source: None, media: "v".into(), src_in: Time::ZERO, audio: None, look: Look::default(), speed: Default::default() })]));
    p.save(&d).unwrap();
    let render = |out: &str, no_mattes: bool| run(Cmd::Render { project: d.clone(), out: d.join(out), from: None, to: None, bitrate: 2, code_workers: 1, codec: "h264".into(), size: None, fps: None, no_mattes, target_lufs: None, limiter_ceiling_dbtp: None, srt: false, srt_out: None, clean: false, delivery: Default::default() });

    // --no-mattes leaves the item unprepared, so the export itself refuses it.
    assert!(render("skipped.mp4", true).is_err());
    assert!(Project::load(&d).unwrap().tracks.iter().all(|t| t.name != "Cutout"));

    let done = render("out.mp4", false).unwrap();
    let after = Project::load(&d).unwrap();
    assert!(done["mattes"].as_array().is_some_and(|m| m.len() == 1), "{done}");
    assert!(after.tracks.iter().any(|t| t.name == "Cutout"), "no cutout track");
    assert!(after.media.keys().any(|k| k.starts_with("matte-clip")), "no matte media");
    assert!(std::fs::metadata(d.join("out.mp4")).unwrap().len() > 0);

    // Prepared once: a second render and a preview add nothing.
    assert_eq!(render("again.mp4", false).unwrap()["mattes"], json!([]));
    let preview = run(Cmd::Preview { project: d.clone(), from: None, to: None, out: Some(d.join("p.mp4")), no_mattes: false }).unwrap();
    assert_eq!(preview["mattes"], json!([]));
    assert_eq!(Project::load(&d).unwrap().tracks.len(), after.tracks.len());
    std::fs::remove_dir_all(&d).unwrap();
}

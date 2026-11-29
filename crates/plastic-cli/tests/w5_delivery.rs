//! Colour tools and delivery, end to end: CLI command, file on disk, decoded or parsed, literal values.
use plastic_core::model::{Canvas, CaptionStyle, Content, Item, Look, Media, MediaKind, Project, Speed, Track, TrackKind};
use plastic_core::time::Time;
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

struct Fixture(PathBuf);

impl Fixture {
    fn new(tag: &str) -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("plastic-w5-{tag}-{}-{n}-{stamp}", std::process::id()));
        for folder in ["home", "library", "cut.plastic"] {
            fs::create_dir_all(dir.join(folder)).unwrap();
        }
        Self(dir)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    /// An RGB PNG inside the project folder.
    fn png(&self, name: &str, (w, h): (u32, u32), color: impl Fn(u32, u32) -> [u8; 3]) {
        let color = &color;
        let pixels: Vec<u8> = (0..h).flat_map(|y| (0..w).flat_map(move |x| color(x, y))).collect();
        let mut encoder = png::Encoder::new(fs::File::create(self.path("cut.plastic").join(name)).unwrap(), w, h);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header().unwrap().write_image_data(&pixels).unwrap();
    }

    fn command(&self) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_plastic"));
        cmd.current_dir(&self.0)
            .env("HOME", self.path("home"))
            .env("PLASTIC_LIBRARY", self.path("library"))
            .env("TMPDIR", &self.0);
        cmd
    }

    fn json(&self, args: &[&str]) -> Value {
        let out = self.command().arg("--json").args(args).output().unwrap();
        assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
        serde_json::from_slice(&out.stdout).unwrap()
    }

    fn fails(&self, args: &[&str]) -> String {
        let out = self.command().arg("--json").args(args).output().unwrap();
        assert!(!out.status.success(), "{args:?} should fail");
        String::from_utf8_lossy(&out.stderr).into_owned()
    }

    fn probe(&self, file: &str) -> Value {
        let out = checked(Command::new("ffprobe").current_dir(&self.0)
            .args(["-v", "error", "-of", "json", "-show_streams", file]));
        serde_json::from_slice(&out.stdout).unwrap()
    }

    /// One decoded frame as raw pixels.
    fn frame(&self, file: &str, n: u32, pix_fmt: &str) -> Vec<u8> {
        checked(Command::new("ffmpeg").current_dir(&self.0).args([
            "-nostdin", "-v", "error", "-i", file, "-an", "-vf", &format!("select=eq(n\\,{n})"),
            "-frames:v", "1", "-f", "rawvideo", "-pix_fmt", pix_fmt, "pipe:1",
        ])).stdout
    }

    fn save(&self, canvas: (u32, u32), media: &[(&str, &str, MediaKind)], tracks: Vec<Track>) {
        Project {
            id: "cut".into(),
            name: "Delivery test".into(),
            canvas: Canvas { width: canvas.0, height: canvas.1, fps: 30, sample_rate: 48000 },
            media: media.iter().map(|(id, path, kind)| ((*id).into(), Media { name: (*id).into(), path: path.into(), kind: kind.clone() })).collect(),
            tracks,
            markers: Vec::new(),
            provenance: None,
        }
        .save(&self.path("cut.plastic"))
        .unwrap();
    }

    fn project(&self) -> Value {
        let file: Value = serde_json::from_slice(&fs::read(self.path("cut.plastic/project.json")).unwrap()).unwrap();
        file["project"].clone()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn checked(cmd: &mut Command) -> Output {
    let out = cmd.output().unwrap();
    assert!(out.status.success(), "{cmd:?}: {}", String::from_utf8_lossy(&out.stderr));
    out
}

fn track(id: &str, kind: TrackKind, items: Vec<Item>) -> Track {
    Track { id: id.into(), name: id.into(), kind, visible: true, muted: false, locked: false, solo: false, unsupported: Default::default(), items }
}

fn item(id: &str, start: f64, end: f64, content: Content) -> Item {
    Item { id: id.into(), name: id.into(), start: Time::from_secs_ms(start), end: Time::from_secs_ms(end), hidden: false, z_index: 0.0, unsupported: Default::default(), content }
}

fn image(media: &str, look: Look) -> Content {
    Content::Image { media: media.into(), look }
}

fn still(w: u32, h: u32) -> MediaKind {
    MediaKind::Image { width: w, height: h }
}

/// One full-canvas image from 0 to `end` seconds.
fn plain(f: &Fixture, size: (u32, u32), color: [u8; 3], end: f64) {
    f.png("plate.png", size, |_, _| color);
    f.save(size, &[("plate", "plate.png", still(size.0, size.1))],
        vec![track("video", TrackKind::Video, vec![item("clip", 0.0, end, image("plate", Look::default()))])]);
}

fn png_pixels(path: &Path) -> (u32, u32, Vec<u8>) {
    let mut reader = png::Decoder::new(std::io::BufReader::new(fs::File::open(path).unwrap())).read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buf).unwrap();
    buf.truncate(info.buffer_size());
    assert_eq!(info.color_type, png::ColorType::Rgba, "{path:?}");
    (info.width, info.height, buf)
}

fn mean(rgba: &[u8], channels: usize) -> Vec<f64> {
    let n = (rgba.len() / channels) as f64;
    (0..3).map(|c| rgba.chunks_exact(channels).map(|p| f64::from(p[c])).sum::<f64>() / n).collect()
}

#[test]
fn scopes_measure_a_solid_red_frame_in_png_and_json() {
    let f = Fixture::new("scopes");
    plain(&f, (256, 144), [255, 0, 0], 1.0);
    let report = f.json(&["scopes", "cut.plastic", "--at", "0.5", "--kind", "waveform,histogram", "-o", "scope.png"]);
    let frame = &report["frames"][0];
    let stats = &frame["stats"];
    let pixels = 256 * 144;
    assert_eq!(stats["histogram"][255], json!([pixels, 0, 0]));
    assert_eq!(stats["histogram"][0], json!([0, pixels, pixels]));
    let luma = stats["meanLuma"].as_f64().unwrap();
    assert!((luma - 54.2).abs() <= 0.2, "{luma}");
    assert!(stats["waveform"].as_array().unwrap().iter().all(|column| *column == json!([54, 54])), "{}", stats["waveform"]);
    assert_eq!(frame["scopes"], json!([
        {"kind": "waveform", "out": "scope-waveform.png"},
        {"kind": "histogram", "out": "scope-histogram.png"},
    ]));

    let (w, h, wave) = png_pixels(&f.path("scope-waveform.png"));
    assert_eq!((w, h), (256, 256));
    let lit = |px: &[u8]| px[..3] != [0, 0, 0];
    for x in 0..256 {
        let rows: Vec<usize> = (0..256).filter(|y| lit(&wave[(y * 256 + x) * 4..])).collect();
        assert_eq!(rows, [201], "waveform column {x}: luma 54 sits on row 201");
    }
    let (_, _, histogram) = png_pixels(&f.path("scope-histogram.png"));
    assert_eq!(histogram[(255 * 4)..(255 * 4 + 3)], [255, 0, 0], "red fills the top of the right-hand bin");
    assert_eq!(histogram[..3], [0, 255, 255], "green and blue fill the left-hand bin");
}

#[test]
fn auto_white_balance_writes_temperature_and_tint_that_render_neutral() {
    let f = Fixture::new("wb");
    plain(&f, (64, 36), [140, 128, 115], 1.0);
    let before = fs::read(f.path("cut.plastic/project.json")).unwrap();
    let dry = f.json(&["color", "auto", "cut.plastic", "clip", "--dry-run"]);
    assert_eq!(fs::read(f.path("cut.plastic/project.json")).unwrap(), before, "a dry run saves nothing");
    let revisions = f.json(&["history", "cut.plastic"])["revisions"].as_array().unwrap().len();

    let report = f.json(&["color", "auto", "cut.plastic", "clip", "--mode", "wb"]);
    assert_eq!(report["sliders"], dry["sliders"]);
    let sliders = &f.project()["tracks"][0]["items"][0]["look"]["color"]["sliders"];
    for key in ["temperature", "tint", "exposure", "contrast"] {
        assert!((sliders[key].as_f64().unwrap() - report["sliders"][key].as_f64().unwrap()).abs() < 1e-4, "{key}: {sliders}");
    }
    assert!((sliders["temperature"].as_f64().unwrap() + 49.02).abs() < 0.05, "{sliders}");
    assert!((sliders["tint"].as_f64().unwrap() + 1.31).abs() < 0.05, "{sliders}");
    assert_eq!(sliders["exposure"], 0.0, "white balance leaves exposure alone");
    let history = f.json(&["history", "cut.plastic"])["revisions"].clone();
    assert_eq!(history.as_array().unwrap().len(), revisions + 1, "one undo step");

    f.json(&["look", "cut.plastic", "--fresh", "--at", "0.5", "--out", "frames"]);
    let (_, _, rendered) = png_pixels(&f.path("frames/frame-0.500.png"));
    for value in mean(&rendered, 4) {
        assert!((value - 128.0).abs() <= 2.0, "{:?}", mean(&rendered, 4));
    }
}

#[test]
fn auto_colour_maps_the_robust_black_and_white_points_to_the_ends() {
    let f = Fixture::new("levels");
    f.png("plate.png", (64, 36), |x, _| if x < 32 { [26; 3] } else { [230; 3] });
    f.save((64, 36), &[("plate", "plate.png", still(64, 36))],
        vec![track("video", TrackKind::Video, vec![item("clip", 0.0, 1.0, image("plate", Look::default()))])]);
    let report = f.json(&["color", "auto", "cut.plastic", "clip", "--mode", "color", "--at", "0.5"]);
    assert_eq!(report["sliders"]["temperature"], 0.0);
    f.json(&["look", "cut.plastic", "--fresh", "--at", "0.5", "--out", "frames"]);
    let (w, _, rendered) = png_pixels(&f.path("frames/frame-0.500.png"));
    let px = |x: u32, y: u32| &rendered[((y * w + x) * 4) as usize..][..3];
    assert!(px(8, 18).iter().all(|&v| v <= 3), "black point {:?}", px(8, 18));
    assert!(px(56, 18).iter().all(|&v| v >= 252), "white point {:?}", px(56, 18));
}

/// V1 holds a 2 s cut at record 1 s and a 2x retime at 4 s; V2 holds a still.
fn interchange(f: &Fixture) {
    fs::write(f.path("cut.plastic/source.mov"), b"not decoded").unwrap();
    f.png("logo.png", (16, 16), |_, _| [255; 3]);
    let video = |src_in, speed| Content::Video { media: "source".into(), src_in, audio: None, audio_source: None, look: Look::default(), speed };
    let fast = Speed { rate: 2.0, source_end: Some(Time::from_secs_ms(2.0)), ..Speed::default() };
    f.save((64, 36), &[
        ("source", "source.mov", MediaKind::Video { width: 64, height: 36, duration: Time::from_secs_ms(4.0), has_audio: false }),
        ("logo", "logo.png", still(16, 16)),
    ], vec![
        track("titles", TrackKind::Video, vec![item("logo", 0.0, 1.0, image("logo", Look::default()))]),
        track("video", TrackKind::Video, vec![
            item("a", 1.0, 3.0, video(Time::ZERO, Speed::default())),
            item("b", 4.0, 5.0, video(Time::ZERO, fast)),
        ]),
    ]);
}

#[test]
fn edl_export_writes_cmx3600_events_and_reports_the_lost_lane() {
    let f = Fixture::new("edl");
    interchange(&f);
    let report = f.json(&["export", "cut.plastic", "edit.edl", "--format", "edl"]);
    assert!(report["warnings"].as_array().unwrap().contains(&json!("EDL carries one video track; 1 upper video lane(s) were not exported")), "{report}");
    let text = fs::read_to_string(f.path("edit.edl")).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[..4], ["TITLE: Plastic timeline", "FCM: NON-DROP FRAME", "", "001  AX       V     C        00:00:00:00 00:00:02:00 00:00:01:00 00:00:03:00"]);
    assert_eq!(lines[4], "* FROM CLIP NAME: source.mov");
    assert!(lines[5].starts_with("* SOURCE FILE: /") && lines[5].ends_with("/cut.plastic/source.mov"), "{}", lines[5]);
    assert_eq!(lines[7..9], ["002  AX       V     C        00:00:00:00 00:00:02:00 00:00:04:00 00:00:05:00", "M2   AX       060.0                00:00:00:00"]);
    assert_eq!(text.matches("AX       V").count(), 2, "the still on V2 is not an event");
}

#[test]
fn otio_export_writes_tracks_gaps_clips_references_and_retimes() {
    let f = Fixture::new("otio");
    interchange(&f);
    f.json(&["export", "cut.plastic", "edit.otio", "--format", "otio"]);
    let otio: Value = serde_json::from_slice(&fs::read(f.path("edit.otio")).unwrap()).unwrap();
    let time = |value: f64| json!({"OTIO_SCHEMA": "RationalTime.1", "rate": 30.0, "value": value});
    let range = |start: f64, duration: f64| json!({"OTIO_SCHEMA": "TimeRange.1", "start_time": time(start), "duration": time(duration)});
    assert_eq!(otio["OTIO_SCHEMA"], "Timeline.1");
    assert_eq!(otio["global_start_time"], time(0.0));
    assert_eq!(otio["tracks"]["OTIO_SCHEMA"], "Stack.1");
    let tracks = otio["tracks"]["children"].as_array().unwrap();
    assert_eq!(tracks.iter().map(|t| (t["OTIO_SCHEMA"].clone(), t["name"].clone(), t["kind"].clone())).collect::<Vec<_>>(),
        [(json!("Track.1"), json!("V1"), json!("Video")), (json!("Track.1"), json!("V2"), json!("Video"))]);
    let v1 = tracks[0]["children"].as_array().unwrap();
    assert_eq!(v1.iter().map(|c| c["OTIO_SCHEMA"].as_str().unwrap()).collect::<Vec<_>>(), ["Gap.1", "Clip.2", "Gap.1", "Clip.2"]);
    assert_eq!(v1[0]["source_range"], range(0.0, 30.0));
    assert_eq!(v1[1]["source_range"], range(0.0, 60.0));
    assert_eq!(v1[1]["effects"], json!([]));
    assert_eq!(v1[1]["active_media_reference_key"], "DEFAULT_MEDIA");
    let reference = &v1[1]["media_references"]["DEFAULT_MEDIA"];
    assert_eq!(reference["OTIO_SCHEMA"], "ExternalReference.1");
    assert_eq!(reference["available_range"], range(0.0, 120.0));
    let url = reference["target_url"].as_str().unwrap();
    assert!(url.starts_with("file://localhost/") && url.ends_with("/cut.plastic/source.mov"), "{url}");
    assert_eq!(v1[2]["source_range"], range(0.0, 30.0));
    assert_eq!(v1[3]["source_range"], range(0.0, 30.0), "the retimed cut keeps its record length");
    assert_eq!(v1[3]["effects"], json!([{"OTIO_SCHEMA": "LinearTimeWarp.1", "metadata": {}, "name": "", "effect_name": "LinearTimeWarp", "time_scalar": 2.0}]));
}

fn captioned(f: &Fixture) {
    f.png("plate.png", (64, 36), |_, _| [0; 3]);
    let style = CaptionStyle { preset: "classic".into(), position: None, transform: None, opacity: 1.0, segments: vec![], highlight: String::new(), overrides: Default::default() };
    f.save((64, 36), &[("plate", "plate.png", still(64, 36))], vec![
        track("captions", TrackKind::Caption, vec![item("cap", 0.2, 0.7, Content::Caption { text: "Hello, 2024".into(), style, words: vec![] })]),
        track("video", TrackKind::Video, vec![item("clip", 0.0, 1.0, image("plate", Look::default()))]),
    ]);
}

#[test]
fn vtt_sidecar_and_mov_text_track_carry_the_edited_captions() {
    let f = Fixture::new("subs");
    captioned(&f);
    let report = f.json(&["export", "cut.plastic", "final.mp4", "--vtt", "--subtitle-track", "--size", "64x36", "--fps", "30"]);
    assert_eq!(report["vtt"], "final.vtt");
    assert_eq!(fs::read_to_string(f.path("final.vtt")).unwrap(), "WEBVTT\n\n00:00:00.200 --> 00:00:00.700\nHello, 2024\n\n");
    let streams = f.probe("final.mp4")["streams"].clone();
    let subtitle = streams.as_array().unwrap().iter().find(|s| s["codec_type"] == "subtitle").expect("a subtitle stream");
    assert_eq!(subtitle["codec_name"], "mov_text");
    let cues = checked(Command::new("ffmpeg").current_dir(&f.0)
        .args(["-nostdin", "-v", "error", "-i", "final.mp4", "-map", "0:s:0", "-f", "srt", "pipe:1"])).stdout;
    assert_eq!(String::from_utf8(cues).unwrap().replace('\r', ""), "1\n00:00:00,200 --> 00:00:00,700\nHello, 2024\n\n");
}

#[test]
fn subtitle_track_without_captions_refuses_before_rendering() {
    let f = Fixture::new("nosubs");
    plain(&f, (64, 36), [0; 3], 0.5);
    let error = f.fails(&["export", "cut.plastic", "final.mp4", "--subtitle-track", "--size", "64x36", "--fps", "30"]);
    assert!(error.contains("--subtitle-track needs at least one visible caption"), "{error}");
    assert!(!f.path("final.mp4").exists());
}

#[test]
fn timecode_burn_in_matches_the_glyph_reference_and_counts_frames() {
    let f = Fixture::new("timecode");
    plain(&f, (640, 360), [0; 3], 2.1);
    f.json(&["export", "cut.plastic", "tc.mp4", "--timecode", "--size", "640x360", "--fps", "30", "--bitrate", "50"]);
    let reference = |label: &str| {
        let mut rgba = [0, 0, 0, 255].repeat(640 * 360);
        let rect = plastic_render::export::burn_timecode(&mut rgba, 640, 360, 30, label).unwrap();
        (rect, rgba)
    };
    let ([x, y, w, h], zero) = reference("00:00:00:00");
    let (_, two) = reference("00:00:02:00");
    let region = |rgb: &[u8], channels: usize| -> Vec<u8> {
        (y..y + h).flat_map(|row| (x..x + w).flat_map(move |col| {
            let i = (row * 640 + col) as usize * channels;
            [rgb[i], rgb[i + 1], rgb[i + 2]]
        })).collect()
    };
    let mean_diff = |a: &[u8], b: &[u8]| a.iter().zip(b).map(|(a, b)| f64::from(a.abs_diff(*b))).sum::<f64>() / a.len() as f64;
    let first = region(&f.frame("tc.mp4", 0, "rgb24"), 3);
    let sixtieth = region(&f.frame("tc.mp4", 60, "rgb24"), 3);
    assert!(mean_diff(&first, &region(&zero, 4)) < 4.0, "frame 0 matches 00:00:00:00: {}", mean_diff(&first, &region(&zero, 4)));
    assert!(mean_diff(&sixtieth, &region(&two, 4)) < 4.0, "frame 60 matches 00:00:02:00: {}", mean_diff(&sixtieth, &region(&two, 4)));
    let changed = first.as_chunks::<3>().0.iter().zip(sixtieth.as_chunks::<3>().0).filter(|(a, b)| a[0].abs_diff(b[0]) > 64).count();
    assert!(changed > 20, "the seconds digit changed in {changed} pixels");
    assert!(region(&zero, 4).iter().any(|&v| v > 200), "the reference draws white digits");
}

#[test]
fn image_watermark_blends_the_png_colour_at_the_given_opacity() {
    let f = Fixture::new("watermark");
    plain(&f, (640, 360), [0; 3], 0.5);
    f.png("logo.png", (32, 32), |_, _| [0, 200, 100]);
    let near = |got: &[u8], want: [u8; 3]| got.iter().zip(want).all(|(g, w)| g.abs_diff(w) <= 4);
    f.json(&["export", "cut.plastic", "box.mp4", "--watermark-image", "cut.plastic/logo.png,16:16:64:64,0.5", "--size", "640x360", "--fps", "30", "--bitrate", "50"]);
    let frame = f.frame("box.mp4", 0, "rgb24");
    let px = |x: usize, y: usize| &frame[(y * 640 + x) * 3..][..3];
    assert!(near(px(24, 24), [0, 100, 50]), "box corner {:?}", px(24, 24));
    assert!(near(px(72, 72), [0, 100, 50]), "scaled to 64x64 {:?}", px(72, 72));
    assert!(near(px(100, 100), [0, 0, 0]), "outside the box {:?}", px(100, 100));

    f.json(&["export", "cut.plastic", "corner.mp4", "--watermark-image", "cut.plastic/logo.png,top-left", "--size", "640x360", "--fps", "30", "--bitrate", "50"]);
    let frame = f.frame("corner.mp4", 0, "rgb24");
    let margin = 16;
    assert!(near(&frame[((margin + 4) * 640 + margin + 4) * 3..][..3], [0, 200, 100]), "opaque corner mark");
}

#[test]
fn render_alpha_writes_prores_4444_with_straight_alpha() {
    let f = Fixture::new("alpha");
    f.png("red.png", (64, 64), |_, _| [255, 0, 0]);
    let mut look = Look::default();
    look.transform.scale = 0.5;
    f.save((640, 360), &[("red", "red.png", still(64, 64))],
        vec![track("video", TrackKind::Video, vec![item("clip", 0.0, 0.5, image("red", look))])]);
    f.json(&["render", "cut.plastic", "-o", "alpha.mov", "--alpha"]);
    // FFmpeg 9 decodes every ProRes 4444 stream as yuva444p12le; the profile names what was written.
    let video = f.probe("alpha.mov")["streams"][0].clone();
    assert_eq!((video["codec_name"].as_str(), video["profile"].as_str(), video["codec_tag_string"].as_str()), (Some("prores"), Some("4444"), Some("ap4h")));
    assert!(video["pix_fmt"].as_str().is_some_and(|f| f.starts_with("yuva444p")), "{video}");
    let rgba = f.frame("alpha.mov", 0, "rgba");
    let px = |x: usize, y: usize| &rgba[(y * 640 + x) * 4..][..4];
    assert_eq!(px(5, 5)[3], 0, "transparent corner");
    assert!(px(320, 180).iter().zip([255, 0, 0, 255]).all(|(g, w)| g.abs_diff(w) <= 3), "opaque red {:?}", px(320, 180));
}

#[test]
fn presets_export_a_batch_named_by_preset_and_refuse_collisions_first() {
    let f = Fixture::new("presets");
    plain(&f, (640, 360), [255, 0, 0], 0.2);
    let error = f.fails(&["export", "cut.plastic", "dup.mp4", "--preset", "youtube", "--preset", "youtube"]);
    assert!(error.contains("alias each other"), "{error}");
    assert!(!f.path("dup-youtube.mp4").exists(), "nothing rendered before the refusal");
    let error = f.fails(&["export", "cut.plastic", "one.mov", "--preset", "youtube"]);
    assert!(error.contains("preset youtube writes .mp4"), "{error}");

    let report = f.json(&["export", "cut.plastic", "out.mp4", "--preset", "web-1080p30", "--preset", "alpha"]);
    assert_eq!(report["exports"].as_array().unwrap().iter().map(|e| e["out"].clone()).collect::<Vec<_>>(),
        [json!("out-web-1080p30.mp4"), json!("out-alpha.mov")]);
    let web = f.probe("out-web-1080p30.mp4")["streams"][0].clone();
    assert_eq!((web["codec_name"].as_str(), web["width"].as_u64(), web["height"].as_u64(), web["r_frame_rate"].as_str()),
        (Some("h264"), Some(1920), Some(1080), Some("30/1")));
    let alpha = f.probe("out-alpha.mov")["streams"][0].clone();
    assert_eq!((alpha["profile"].as_str(), alpha["width"].as_u64(), alpha["height"].as_u64()), (Some("4444"), Some(640), Some(360)));
    assert!(alpha["pix_fmt"].as_str().is_some_and(|f| f.starts_with("yuva444p")), "{alpha}");
}

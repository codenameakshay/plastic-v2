use plastic_core::{model::*, plan::audio_segments, time::Time, tsx};
use plastic_media::audio::Mixer;
use plastic_render::export::Frames;
use serde_json::Value;
use std::{
    collections::BTreeMap,
    fs::{self, File},
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

const CONTRACTS: &str = include_str!("../../../parity/contracts/tsx.toml");
const WIDTH: u32 = 320;
const HEIGHT: u32 = 180;
const FPS: u32 = 24;
const RATE: u32 = 48000;
const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
const PLASTIC: &str = env!("CARGO_BIN_EXE_plastic");

fn retryable_draw_check(args: &[&str], stdout: &[u8]) -> bool {
    args.starts_with(&["source", "check"])
        && String::from_utf8_lossy(stdout).contains("code draw check timed out (")
}

fn contract(id: &str) -> BTreeMap<&str, Value> {
    let section = format!("[\"{id}\"]");
    let mut lines = CONTRACTS.lines();
    assert!(lines.any(|line| line == section), "{id}");
    lines
        .take_while(|line| !line.is_empty())
        .map(|line| {
            let (key, value) = line.split_once(" = ").unwrap();
            (key, serde_json::from_str(value).unwrap())
        })
        .collect()
}

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "plastic-tsx-render-{}-{}.plastic",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }

    fn png(&self, name: &str, w: u32, h: u32, pixel: impl Fn(u32, u32) -> [u8; 3]) {
        let color: Vec<u8> = (0..h)
            .flat_map(|y| (0..w).flat_map(|x| pixel(x, y)).collect::<Vec<_>>())
            .collect();
        let mut png = png::Encoder::new(File::create(self.0.join(name)).unwrap(), w, h);
        png.set_color(png::ColorType::Rgb);
        png.set_depth(png::BitDepth::Eight);
        png.write_header()
            .unwrap()
            .write_image_data(&color)
            .unwrap();
    }

    fn ffmpeg(&self, args: &[&str]) {
        let out = Command::new("ffmpeg")
            .current_dir(&self.0)
            .args([
                "-nostdin",
                "-v",
                "error",
                "-filter_threads",
                "1",
                "-filter_complex_threads",
                "1",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    fn prepare(&self, source: &str) -> Project {
        if source.contains("grade.cube") {
            fs::write(self.0.join("grade.cube"), "LUT_3D_SIZE 2\n0 0 0\n1 1 1\n0 0 0\n1 1 1\n0 0 0\n1 1 1\n0 0 0\n1 1 1\n").unwrap();
        }
        let mut media = BTreeMap::new();
        let duration = Time::from_millis(4000);
        let fixture = [
            (
                "still",
                "still.png",
                MediaKind::Image {
                    width: WIDTH,
                    height: HEIGHT,
                },
            ),
            (
                "alt",
                "alt.png",
                MediaKind::Image {
                    width: WIDTH,
                    height: HEIGHT,
                },
            ),
            (
                "square",
                "square.png",
                MediaKind::Image {
                    width: HEIGHT,
                    height: HEIGHT,
                },
            ),
            (
                "banner",
                "banner.png",
                MediaKind::Image {
                    width: 640,
                    height: HEIGHT,
                },
            ),
            (
                "panorama",
                "panorama.mov",
                MediaKind::Video {
                    width: 640,
                    height: HEIGHT,
                    duration,
                    has_audio: false,
                },
            ),
            (
                "film",
                "film.mov",
                MediaKind::Video {
                    width: WIDTH,
                    height: HEIGHT,
                    duration,
                    has_audio: true,
                },
            ),
            (
                "portrait",
                "portrait.mov",
                MediaKind::Video {
                    width: HEIGHT,
                    height: WIDTH,
                    duration,
                    has_audio: false,
                },
            ),
            ("tone", "tone.wav", MediaKind::Audio { duration }),
            ("other", "other.wav", MediaKind::Audio { duration }),
        ];
        for (id, path, kind) in fixture {
            if source.contains(&format!("\"{id}\"")) {
                media.insert(
                    id.into(),
                    Media {
                        name: id.into(),
                        path: self.0.join(path),
                        kind,
                    },
                );
            }
        }
        if media.contains_key("still") || media.contains_key("film") {
            self.png("still.png", WIDTH, HEIGHT, |x, y| {
                if x < 80 {
                    [37, 25, 63]
                } else if x >= 240 {
                    [184, 112, 72]
                } else if y >= 140 {
                    [192, 132, 48]
                } else {
                    [144, 96, 48]
                }
            });
        }
        if media.contains_key("alt") {
            self.png("alt.png", WIDTH, HEIGHT, |_, _| [24, 60, 194]);
        }
        if media.contains_key("banner") || media.contains_key("panorama") {
            self.png("banner.png", 640, HEIGHT, |_, _| [144, 96, 48]);
        }
        if media.contains_key("panorama") {
            self.ffmpeg(&[
                "-loop",
                "1",
                "-framerate",
                "24",
                "-i",
                "banner.png",
                "-t",
                "4",
                "-c:v",
                "libx264",
                "-threads",
                "1",
                "-pix_fmt",
                "yuv420p",
                "panorama.mov",
            ]);
        }
        if media.contains_key("portrait") {
            self.png("portrait.png", HEIGHT, WIDTH, |_, _| [48, 64, 190]);
            self.ffmpeg(&[
                "-loop",
                "1",
                "-framerate",
                "24",
                "-i",
                "portrait.png",
                "-t",
                "4",
                "-c:v",
                "libx264",
                "-threads",
                "1",
                "-pix_fmt",
                "yuv420p",
                "portrait.mov",
            ]);
        }
        if media.contains_key("tone") || media.contains_key("film") {
            write_tone(&self.0.join("tone.wav"), |i| {
                if i < RATE { 3600 } else { 13000 }
            });
        }
        if media.contains_key("other") {
            write_tone(&self.0.join("other.wav"), |_| 200);
        }
        if media.contains_key("film") {
            self.png("late.png", WIDTH, HEIGHT, |_, _| [48, 210, 76]);
            self.ffmpeg(&[
                "-loop",
                "1",
                "-framerate",
                "24",
                "-t",
                "1",
                "-i",
                "still.png",
                "-loop",
                "1",
                "-framerate",
                "24",
                "-t",
                "3",
                "-i",
                "late.png",
                "-i",
                "tone.wav",
                "-filter_complex",
                "[0:v][1:v]concat=n=2:v=1:a=0[v]",
                "-map",
                "[v]",
                "-map",
                "2:a",
                "-c:v",
                "libx264",
                "-threads",
                "1",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "pcm_s16le",
                "film.mov",
            ]);
        }
        Project {
            id: "render-contract".into(),
            name: "TSX render contract".into(),
            canvas: Canvas {
                width: if source.contains("<caption ") {
                    1920
                } else {
                    WIDTH
                },
                height: if source.contains("<caption ") {
                    1080
                } else {
                    HEIGHT
                },
                fps: FPS,
                sample_rate: RATE,
            },
            tracks: vec![],
            provenance: None,
            markers: vec![],
            media,
        }
    }

    fn command(&self) -> Command {
        let mut command = Command::new(PLASTIC);
        command
            .current_dir(&self.0)
            .env("PLASTIC_HOME", ROOT)
            .env("PLASTIC_LIBRARY", self.0.join("library"))
            .env("PLASTIC_CODE_CACHE", self.0.join("frames-cache"));
        command
    }

    fn cli(&self, args: &[&str]) -> Value {
        let run = || self.command().args(args).output().unwrap();
        let mut output = run();
        if !output.status.success() && retryable_draw_check(args, &output.stdout) {
            // Retry the same read-only check once when the browser is under load.
            output = run();
        }
        assert!(
            output.status.success(),
            "{args:?}: {}\n{}",
            String::from_utf8_lossy(&output.stderr),
            String::from_utf8_lossy(&output.stdout),
        );
        serde_json::from_slice(&output.stdout).unwrap()
    }

    fn check(&self, base: &Project, source: &str) -> Value {
        base.save(&self.0).unwrap();
        fs::write(self.0.join("authored.tsx"), source).unwrap();
        let project_file = self.0.join("project.json");
        let before = fs::read(&project_file).unwrap();
        let result = self.cli(&["source", "check", self.0.to_str().unwrap(), "authored.tsx"]);
        assert_eq!(result["ok"], true, "{result}");
        assert!(
            result["diagnostics"]
                .as_array()
                .unwrap()
                .iter()
                .all(|diag| diag["severity"] != "error"),
            "{result}"
        );
        assert_eq!(fs::read(project_file).unwrap(), before);
        result
    }

    fn check_pending_delivery(&self, p: &Project) {
        p.save(&self.0).unwrap();
        let out = self.0.join("pending.mp4");
        let output = self
            .command()
            .args([
                "render",
                self.0.to_str().unwrap(),
                "--out",
                out.to_str().unwrap(),
                "--from",
                "0",
                "--to",
                "0.04",
                "--no-mattes",
            ])
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{stderr}");
        assert!(
            stderr.contains("pending placeholder(s) block export: subject"),
            "{stderr}"
        );
        assert!(!out.exists());

        let opts = plastic_render::export::ExportOptions {
            out: out.clone(),
            frames: Some(0..1),
            bitrate_mbps: 4,
            repo_root: PathBuf::from(ROOT),
            code_workers: 1,
            cancel: Default::default(),
            codec: Default::default(),
            size: None,
            fps: None,
        };
        let err = plastic_render::export::export(p, &self.0, &opts, &mut |_, _, _| {})
            .expect_err("the shared exporter must also reject pending items");
        assert!(err.to_string().contains("pending placeholder(s) block export: subject"), "{err:#}");
        assert!(!out.exists());
    }
}

#[test]
fn crop_composes_with_auto_reframe_and_authored_transform() {
    let fixture = Fixture::new();
    let source = r#"<timeline><track kind="video"><image id="subject" src="banner"
        start={0} end={2} crop={{"left":50}} /></track></timeline>"#;
    let base = fixture.prepare(source);
    let mut renderer = None;
    let draws = |frame: &[u8], x: usize, y: usize| frame[(y * WIDTH as usize + x) * 4] > 100;
    let render = |source: &str, renderer: &mut Option<Frames>| {
        let p = tsx::apply(None, &base, source, &fixture.0, true).unwrap().project;
        frames(p, &fixture, 12, renderer)
    };
    let cover = render(source, &mut renderer);
    assert!(!draws(&cover, 100, 25) && draws(&cover, 270, 25));
    let moved = source.replace("crop=", r#"autoReframe={true} transform={{"x":108,"y":0,"scale":1,"rotation":0}} crop="#);
    let fitted = render(&moved, &mut renderer);
    assert!(!draws(&fitted, 270, 25), "explicit transform keeps the fitted height");
    assert!(!draws(&fitted, 170, 90) && draws(&fitted, 190, 90), "the authored pan moves the crop edge");
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn write_tone(path: &Path, amplitude: impl Fn(u32) -> i16) {
    let len = RATE * 4 * 2;
    let mut bytes = Vec::with_capacity((44 + len) as usize);
    bytes.extend(b"RIFF");
    bytes.extend((36 + len).to_le_bytes());
    bytes.extend(b"WAVEfmt ");
    bytes.extend(16u32.to_le_bytes());
    bytes.extend(1u16.to_le_bytes()); // integer PCM
    bytes.extend(1u16.to_le_bytes()); // mono
    bytes.extend(RATE.to_le_bytes());
    bytes.extend((RATE * 2).to_le_bytes());
    bytes.extend(2u16.to_le_bytes());
    bytes.extend(16u16.to_le_bytes());
    bytes.extend(b"data");
    bytes.extend(len.to_le_bytes());
    for i in 0..RATE * 4 {
        let sign = if i % 96 < 48 { 1 } else { -1 };
        bytes.extend((amplitude(i) * sign).to_le_bytes());
    }
    fs::write(path, bytes).unwrap();
}

fn sound(p: &Project, dir: &Path, start: u64, count: usize) -> f64 {
    let mut mixer = Mixer::new(
        audio_segments(p),
        Box::new(|id| p.media_path(dir, id)),
        RATE,
        start,
    );
    let mut samples = vec![0.0; count * 2];
    mixer.fill(&mut samples).unwrap();
    samples.iter().map(|v| f64::from(v.abs())).sum::<f64>() / samples.len() as f64
}

fn frames(
    project: Project,
    fixture: &Fixture,
    frame: u64,
    renderer: &mut Option<Frames>,
) -> Vec<u8> {
    if project
        .tracks
        .iter()
        .flat_map(|t| &t.items)
        .any(|item| !item.hidden && matches!(&item.content, Content::Code { .. }))
    {
        project.save(&fixture.0).unwrap();
        let output_dir = fixture.0.join("look");
        fs::create_dir_all(&output_dir).unwrap();
        let project = fixture.0.to_str().unwrap();
        let at = ((frame as f64 + 0.001) / f64::from(FPS)).to_string();
        fixture.cli(&[
            "look",
            project,
            "--at",
            &at,
            "--width",
            "320",
            "--out",
            output_dir.to_str().unwrap(),
        ]);
        let mut paths = fs::read_dir(output_dir).unwrap();
        let path = paths.next().unwrap().unwrap().path();
        assert!(paths.next().is_none());
        let mut png = png::Decoder::new(std::io::BufReader::new(File::open(&path).unwrap()))
            .read_info()
            .unwrap();
        let mut bytes = vec![0; png.output_buffer_size().unwrap()];
        let data = png.next_frame(&mut bytes).unwrap();
        assert_eq!((data.width, data.height), (WIDTH, HEIGHT));
        assert_eq!(data.color_type, png::ColorType::Rgba);
        fs::remove_file(path).unwrap();
        return bytes;
    }
    let project = Arc::new(project);
    let gpu = renderer.get_or_insert_with(|| {
        Frames::new(project.clone(), Path::new("."), WIDTH, HEIGHT).unwrap()
    });
    gpu.set_project(project);
    gpu.render(frame).unwrap().to_vec()
}

fn measure(
    p: Project,
    fixture: &Fixture,
    frame: u64,
    spec: &str,
    renderer: &mut Option<Frames>,
) -> f64 {
    let fields: Vec<_> = spec.split_whitespace().collect();
    if let ["audio", start, count] = fields.as_slice() {
        return sound(
            &p,
            &fixture.0,
            start.parse().unwrap(),
            count.parse().unwrap(),
        );
    }
    let rgba = frames(p, fixture, frame, renderer);
    assert_eq!(rgba.len(), (WIDTH * HEIGHT * 4) as usize);
    let lit = || {
        rgba.as_chunks::<4>().0.iter()
            .enumerate()
            .filter(|(_, p)| p[..3].iter().any(|&c| c > 24))
    };
    let at = |x: &str, y: &str| {
        let i = (y.parse::<usize>().unwrap() * WIDTH as usize + x.parse::<usize>().unwrap()) * 4;
        &rgba[i..i + 3]
    };
    let channel = |channel: &str| "rgb".find(channel).unwrap();
    match fields.as_slice() {
        ["pixel", c, x, y] => f64::from(at(x, y)[channel(c)]),
        ["luma", x, y] => {
            let px = at(x, y);
            (0.2126 * f64::from(px[0])) + (0.7152 * f64::from(px[1])) + (0.0722 * f64::from(px[2]))
        }
        ["spread", x, y] => {
            let px = at(x, y);
            f64::from(px.iter().max().unwrap() - px.iter().min().unwrap())
        }
        ["peak-red-excess"] => f64::from(
            rgba.as_chunks::<4>().0.iter()
                .map(|p| p[0].saturating_sub(p[1].max(p[2])))
                .max()
                .unwrap(),
        ),
        ["sum", c] => rgba.as_chunks::<4>().0.iter().map(|p| f64::from(p[channel(c)])).sum(),
        ["mean-lit", c] => {
            lit().map(|(_, p)| f64::from(p[channel(c)])).sum::<f64>() / lit().count().max(1) as f64
        }
        ["area"] => lit().count() as f64,
        ["right"] => lit().map(|(i, _)| i % WIDTH as usize).max().unwrap_or(0) as f64,
        ["bottom"] => lit().map(|(i, _)| i / WIDTH as usize).max().unwrap_or(0) as f64,
        ["height"] => {
            let mut rows = lit().map(|(i, _)| i / WIDTH as usize);
            rows.next()
                .map_or(0, |top| rows.next_back().unwrap_or(top) + 1 - top) as f64
        }
        ["lower-centroid-x"] => {
            let y = (WIDTH * (HEIGHT / 2)) as usize;
            let xs = || {
                lit()
                    .filter(|(i, _)| *i >= y)
                    .map(|(i, _)| i % WIDTH as usize)
            };
            let count = xs().count();
            assert!(count > 0, "the lower line must paint visible pixels");
            xs().sum::<usize>() as f64 / count as f64
        }
        ["centroid-x" | "centroid-y"] => {
            let x = fields[0] == "centroid-x";
            let w = WIDTH as usize;
            let count = lit().count();
            assert!(count > 0, "cannot measure the position of an empty frame");
            lit()
                .map(|(i, _)| if x { i % w } else { i / w })
                .sum::<usize>() as f64
                / count as f64
        }
        _ => panic!("unknown measure {spec}"),
    }
}

fn witness(id: &str) {
    compare_render(id, None).unwrap_or_else(|failure| panic!("{failure}"));
}

fn match_measure(report: &Value, measure: &str) -> f64 {
    let receipts = report["matched"].as_array().expect("source check match receipts");
    if receipts.is_empty() && measure == "match-improvement" {
        return 0.0; // The control did not request a match.
    }
    assert_eq!(receipts.len(), 1, "{report}");
    let [before, after] = ["distance_before", "distance_after"].map(|field| {
        receipts[0][field].as_f64().expect("match distance")
    });
    match measure {
        "match-before" => before,
        "match-after" => after,
        "match-improvement" => before - after,
        _ => panic!("unknown match measure {measure}"),
    }
}

fn render_fixture_source(source: &str) -> String {
    // The shared TSX inventory also serves parser tests. Adapt its legacy
    // zero-argument graphics here for the renderer's input contract (#96).
    source
        .replace(r#""source":"export default function Graphic(){"#, r#""source":"export default function Graphic({ width, height }){"#)
        .replace(r#""source":"export default function G(){"#, r#""source":"export default function G({ width, height }){"#)
        .replace(r#""source":"export default () =>"#, r#""source":"export default (_input) =>"#)
}

fn compare_render(id: &str, substitute: Option<&str>) -> Result<(), String> {
    // The GPU and browser sidecar are shared resources. Run these small samples
    // serially even when the surrounding integration suite runs in parallel.
    static RENDER: Mutex<Option<Frames>> = Mutex::new(None);
    let mut renderer = RENDER
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let row = contract(id);
    let subject = render_fixture_source(substitute.unwrap_or_else(|| row["snippet"].as_str().unwrap()));
    let control = render_fixture_source(row["control"].as_str().unwrap());
    let (subject, control) = (subject.as_str(), control.as_str());
    let fixture = Fixture::new();
    let base = fixture.prepare(&format!("{subject}{control}"));
    let check = fixture.check(&base, subject);
    let spec = row["measure"].as_str().unwrap();
    if spec.starts_with("match-") {
        let before = match_measure(&fixture.check(&base, control), spec);
        return compare_measurements(id, &row, before, match_measure(&check, spec));
    }
    let project = |source| {
        let applied = tsx::apply(None, &base, source, &fixture.0, true)
            .unwrap_or_else(|err| panic!("{id}: {err:#}"));
        assert!(
            applied.project.problems().is_empty(),
            "{:?}",
            applied.project.problems()
        );
        if source == subject && row.contains_key("delivery") {
            fixture.check_pending_delivery(&applied.project);
        }
        applied.project
    };
    let frame = row["frame"].as_u64().unwrap();
    let result = if spec == "same-frame" {
        let before = frames(project(control), &fixture, frame, &mut renderer);
        let after = frames(project(subject), &fixture, frame, &mut renderer);
        if !before.as_chunks::<4>().0.iter().any(|px| px[..3].iter().any(|&channel| channel > 24)) {
            Err(format!("{id}: control must draw visible pixels"))
        } else if before != after {
            Err(format!("{id}: metadata changed the rendered frame"))
        } else {
            Ok(())
        }
    } else {
        let before = measure(project(control), &fixture, frame, spec, &mut renderer);
        let after = measure(project(subject), &fixture, frame, spec, &mut renderer);
        compare_measurements(id, &row, before, after)
    };
    if let Some(gpu) = renderer.as_mut() {
        let mut empty = base;
        empty.media.clear();
        gpu.set_project(Arc::new(empty));
    }
    result
}

fn compare_measurements(id: &str, row: &BTreeMap<&str, Value>, before: f64, after: f64) -> Result<(), String> {
    let minimum = row["delta"].as_f64().unwrap();
    assert!(minimum.is_finite() && minimum != 0.0, "{id}: invalid delta");
    let difference = after - before;
    if difference * minimum.signum() >= minimum.abs() {
        return Ok(());
    }
    Err(format!(
        "{id}: {}; measure {} changed {before:.5} → {after:.5} (delta {difference:.5}, required {minimum:+})",
        row["expect"], row["measure"],
    ))
}

#[test]
fn draw_check_retry_covers_browser_and_host_deadlines() {
    for output in [
        b"code draw check timed out (10s)".as_slice(),
        b"code draw check timed out (12s)".as_slice(),
    ] {
        assert!(retryable_draw_check(&["source", "check"], output));
        assert!(!retryable_draw_check(&["source", "apply"], output));
    }
    assert!(!retryable_draw_check(
        &["source", "check"],
        b"code draws no visible pixels"
    ));
}

#[test]
fn render_contracts_detect_removed_audio_video_and_shader_attributes() {
    for (id, attribute) in [
        ("tsx.audio.volume", " volume={25}"),
        ("tsx.track.visible", " visible={false}"),
        ("tsx.shader.shaderComposition.amount", r#","amount":0.25"#),
    ] {
        let row = contract(id);
        let authored = row["snippet"].as_str().unwrap();
        let stripped = authored.replacen(attribute, "", 1);
        assert_ne!(stripped, authored, "{id}: attribute to strip is missing");
        let error = compare_render(id, Some(&stripped)).expect_err(id);
        assert!(error.contains("(delta 0.00000,"), "{error}");
        eprintln!("{error}");
    }
}

#[test]
fn child_order_contracts_detect_removed_top_layer() {
    for (id, child) in [
        ("tsx.timeline.children", r#"<track id="lane" kind="video"><image id="child" start={0} end={2} src="still" /></track>"#),
        ("tsx.track.children", r#"<image id="second" start={0.25} end={2} src="alt" />"#),
    ] {
        witness(id);
        let row = contract(id);
        let source = row["snippet"].as_str().unwrap();
        let stripped = source.replacen(child, "", 1);
        assert_ne!(stripped, source);
        let failure = compare_render(id, Some(&stripped)).expect_err(id);
        assert!(failure.contains(if id == "tsx.track.children" {
            "changed the rendered frame"
        } else {
            "(delta 0.00000,"
        }), "{failure}");
    }
}

#[test]
fn audio_mute_contract_detects_removed_flag() {
    let id = "tsx.audio.muted";
    witness(id);
    let row = contract(id);
    let subject = row["snippet"].as_str().unwrap();
    let stripped = subject.replacen(" muted={true}", "", 1);
    assert_ne!(stripped, subject);
    let failure = compare_render(id, Some(&stripped)).expect_err(id);
    assert!(failure.contains("(delta 0.00000,"), "{failure}");
}

#[test]
fn shader_pending_contract_detects_removed_flag() {
    let id = "tsx.shader.pending";
    witness(id);
    let row = contract(id);
    let subject = row["snippet"].as_str().unwrap();
    let fixture = Fixture::new();
    let base = fixture.prepare(subject);
    base.save(&fixture.0).unwrap();
    let stripped = subject.replacen(" pending={true}", "", 1);
    assert_ne!(stripped, subject);
    fs::write(fixture.0.join("authored.tsx"), stripped).unwrap();
    let output = fixture.command()
        .args(["source", "check", fixture.0.to_str().unwrap(), "authored.tsx"])
        .output().unwrap();
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["ok"], false, "{report}");
    assert!(report["shaders"].to_string().contains("shader subject"), "{report}");
}

#[test]
fn image_subject_occlusion_does_not_change_the_frame() {
    witness("tsx.image.subjectOcclusion");
}

#[test]
fn text_animation_extras_do_not_change_the_frame() {
    witness("tsx.text.textAnimation.unknownAttributes");
}

#[test]
fn color_wheel_contract_detects_removed_y() {
    let id = "tsx.image.colorGrade.wheels.gain.y";
    witness(id);
    let row = contract(id);
    let authored = row["snippet"].as_str().unwrap();
    let stripped = authored.replacen(r#""y":0.25"#, "", 1);
    assert_ne!(stripped, authored);
    let error = compare_render(id, Some(&stripped)).expect_err(id);
    assert!(error.contains("(delta 0.00000,"), "{error}");
    eprintln!("{error}");
}

#[test]
fn color_match_contract_detects_removed_strength() {
    let id = "tsx.image.colorGrade.match.strength";
    witness(id);
    let row = contract(id);
    let authored = row["snippet"].as_str().unwrap();
    let stripped = authored.replacen(r#","strength":0.5"#, "", 1);
    assert_ne!(stripped, authored);
    let error = compare_render(id, Some(&stripped)).expect_err(id);
    assert!(error.contains("(delta 0.00000,"), "{error}");
    eprintln!("{error}");
}

#[test]
fn color_lut_contract_detects_removed_file() {
    let id = "tsx.image.colorGrade.lut.file";
    witness(id);
    let row = contract(id);
    let authored = row["snippet"].as_str().unwrap();
    let stripped = authored.replacen(r#" colorGrade={{"lut":{"file":"./grade.cube"}}}"#, "", 1);
    assert_ne!(stripped, authored);
    let error = compare_render(id, Some(&stripped)).expect_err(id);
    assert!(error.contains("(delta 0.00000,"), "{error}");
    eprintln!("{error}");
}

#[test]
fn caption_render_contract_detects_removed_fallback() {
    let id = "tsx.caption.captionComposition.fallback";
    witness(id);
    let row = contract(id);
    let authored = row["snippet"].as_str().unwrap();
    let stripped = authored.replacen(r#","fallback":"hide""#, "", 1);
    assert_ne!(stripped, authored);
    let error = compare_render(id, Some(&stripped)).expect_err(id);
    assert!(error.contains("(delta 0.00000,"), "{error}");
    eprintln!("{error}");
}

#[test]
fn appearance_render_contracts_detect_removed_values() {
    for (id, attr) in [
        ("tsx.caption.blendMode", r#" blendMode="multiply""#),
        ("tsx.caption.zIndex", " zIndex={20}"),
        ("tsx.adjustment.zIndex", " zIndex={20}"),
        ("tsx.shader.zIndex", " zIndex={20}"),
    ] {
        witness(id);
        let row = contract(id);
        let authored = row["snippet"].as_str().unwrap();
        let stripped = authored.replacen(attr, "", 1);
        assert_ne!(stripped, authored, "{id}");
        let error = compare_render(id, Some(&stripped)).expect_err(id);
        assert!(error.contains("(delta 0.00000,"), "{error}");
        eprintln!("{error}");
    }
}

#[test]
fn caption_crop_contracts_detect_removed_edges() {
    for (id, field) in [
        ("tsx.caption.crop", r#" crop={{"top":0,"right":0,"bottom":0,"left":50}}"#),
        ("tsx.caption.crop.top", r#""top":50,"#),
        ("tsx.caption.crop.left", r#","left":50"#),
        ("tsx.caption.crop.right", r#""right":50,"#),
        ("tsx.caption.crop.bottom", r#""bottom":50,"#),
    ] {
        witness(id);
        let row = contract(id);
        let authored = row["snippet"].as_str().unwrap();
        let stripped = authored.replacen(field, "", 1);
        assert_ne!(stripped, authored, "{id}");
        let error = compare_render(id, Some(&stripped)).expect_err(id);
        assert!(error.contains("(delta 0.00000,"), "{error}");
        eprintln!("{error}");
    }
}

#[test]
fn cli_color_match_check_keeps_project_and_apply_saves_grade() {
    let fixture = Fixture::new();
    let source = r#"<timeline><track id="lane" kind="video"><clip id="subject" start={0} end={2} src="film" colorGrade={{ lut: {preset: "warm", stage: "input", intensity: 0.15}, match: {reference: "alt", strength: 0.9} }} /></track></timeline>"#;
    let base = fixture.prepare(source);
    let check = fixture.check(&base, source);
    let dir = fixture.0.to_str().unwrap();
    let before = check["matched"][0]["distance_before"].as_f64().unwrap();
    let after = check["matched"][0]["distance_after"].as_f64().unwrap();
    assert!(after < before, "{check}");

    let applied = fixture.cli(&["source", "apply", dir, "authored.tsx"]);
    assert_eq!(applied["applied"], true, "{applied}");
    assert_eq!(applied["matched"], check["matched"]);
    let reopened = Project::load(&fixture.0).unwrap();
    let Content::Video { look, .. } = &reopened.tracks[0].items[0].content else {
        panic!("matched clip missing");
    };
    assert!(look.grade.is_some());
    assert!(look.color.curves.is_some());
    let lut = look.color.lut.as_ref().expect("input LUT");
    assert_eq!(lut.stage, plastic_core::color::LutStage::Input);
    assert_eq!(lut.intensity, 0.15);
    assert_eq!(
        lut.source,
        plastic_core::color::LutSource::Preset { name: "warm".into() }
    );
}

fn source_apply(fixture: &Fixture, source: &str) -> Value {
    fs::write(fixture.0.join("authored.tsx"), source).unwrap();
    let applied = fixture.cli(&[
        "source", "apply", fixture.0.to_str().unwrap(), "authored.tsx", "--json",
    ]);
    assert_eq!(applied["applied"], true, "{applied}");
    applied
}

fn source_print(fixture: &Fixture) -> String {
    fixture.cli(&[
        "source", "print", fixture.0.to_str().unwrap(), "--tsx", "--json",
    ])["source"].as_str().unwrap().into()
}

fn replay(fixture: &Fixture, base: &Project, printed: &str) {
    base.save(&fixture.0).unwrap();
    let unpinned = printed.lines().filter(|line| !line.starts_with("// plastic:rev "))
        .collect::<Vec<_>>().join("\n");
    source_apply(fixture, &unpinned);
}

fn render_rgb(fixture: &Fixture, name: &str, from: &str, to: &str) -> Vec<u8> {
    render_rgb_using(fixture, fixture.command(), name, from, to)
}

fn render_rgb_using(fixture: &Fixture, mut plastic: Command, name: &str, from: &str, to: &str) -> Vec<u8> {
    let result = plastic.args([
        "render", fixture.0.to_str().unwrap(), "--out", name, "--from", from,
        "--to", to, "--size", "320x180", "--fps", "24", "--no-mattes", "--json",
    ]).output().unwrap();
    assert!(result.status.success(), "render {name}: {}", String::from_utf8_lossy(&result.stderr));
    let result: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(result["stats"]["frames"], 1, "{result}");
    let out = Command::new("ffmpeg").current_dir(&fixture.0)
        .args(["-nostdin", "-v", "error", "-i", name, "-frames:v", "1", "-pix_fmt", "rgb24",
            "-f", "rawvideo", "pipe:1"]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(out.stdout.len(), (WIDTH * HEIGHT * 3) as usize);
    out.stdout
}

fn white_pixel_count(rgb: &[u8]) -> usize {
    rgb.as_chunks::<3>().0.iter().filter(|px| px.iter().all(|&sample| sample > 200)).count()
}

fn owned_lut_round_trip(kind: &str) {
    let mut fixture = Fixture::new();
    let below = r#"<track id="picture" kind="video"><image id="bg" start={0} end={2} src="still" /></track>"#;
    let tracks = match kind {
        "adjustment" => format!(r#"<track id="grade" kind="adjustment"><adjustment id="subject" start={{0}} end={{2}} GRADE /></track>{below}"#),
        "clip" => r#"<track id="picture" kind="video"><clip id="subject" start={0} end={2} src="film" GRADE /></track>"#.into(),
        "image" => r#"<track id="picture" kind="video"><image id="subject" start={0} end={2} src="still" GRADE /></track>"#.into(),
        _ => panic!("unexpected item kind {kind}"),
    };
    let control = format!("<timeline>{tracks}</timeline>");
    let authored = control.replace("GRADE", r#"colorGrade={{lut:{file:"./grade.cube",intensity:0.75,stage:"input"}}}"#);
    let mut base = fixture.prepare(&authored);
    for media in base.media.values_mut() {
        media.path = media.path.strip_prefix(&fixture.0).unwrap().into();
    }
    base.save(&fixture.0).unwrap();
    source_apply(&fixture, &control.replace("GRADE", ""));
    let before = render_rgb(&fixture, "control.mp4", "0.25", "0.29");
    let applied = source_apply(&fixture, &authored);
    let path = applied["imported_luts"][0]["path"].as_str().expect("owned LUT path");
    assert!(path.starts_with("luts/") && fixture.0.join(path).is_file(), "{path}");
    let graded = render_rgb(&fixture, "graded.mp4", "0.25", "0.29");
    let chroma = |frame: &[u8]| {
        let px = pixel_at(frame, WIDTH as usize / 2, HEIGHT as usize / 2);
        px.iter().max().unwrap() - px.iter().min().unwrap()
    };
    assert!(chroma(&before) > 50 && chroma(&graded) < chroma(&before) / 2,
        "{kind}: LUT must visibly reduce chroma, got {} -> {}", chroma(&before), chroma(&graded));

    let printed = source_print(&fixture);
    let lut_inventory = format!("//\n// luts (use a path below as colorGrade.lut.file):\n//   {}\n", serde_json::json!(path));
    assert!(printed.contains(&lut_inventory), "{printed}");
    let tree = tsx::parse(&printed).unwrap();
    let props = &tree.root.children[0].children[0].props;
    assert_eq!(props.get("colorGrade").and_then(|grade| grade.get("lut")),
        Some(&serde_json::json!({"file":path,"intensity":0.75,"stage":"input"})),
        "{kind}: print must use the project-owned LUT path");
    assert!(!props.get("plastic").is_some_and(|p| {
        p.pointer("/grade/lut").is_some() || p.pointer("/look/color/lut").is_some()
    }), "{kind}: print must not embed samples in the residual");
    fs::rename(fixture.0.join(path), fixture.0.join("hidden.cube")).unwrap();
    // The header lists files currently in luts/, not the references in the timeline.
    assert_eq!(source_print(&fixture), printed.replacen(&lut_inventory, "", 1),
        "{kind}: print must retain the authored LUT reference without reading the file");
    fs::rename(fixture.0.join("hidden.cube"), fixture.0.join(path)).unwrap();
    fs::rename(fixture.0.join("grade.cube"), fixture.0.join("original.cube.bak")).unwrap();

    let moved = fixture.0.with_extension("moved.plastic");
    fs::rename(&fixture.0, &moved).unwrap();
    fixture.0 = moved;
    replay(&fixture, &base, &printed);
    let again = source_print(&fixture);
    assert_eq!(tsx::parse(&again).unwrap().root, tree.root, "{kind}: replay changed printed TSX");
    assert!(render_rgb(&fixture, "replayed.mp4", "0.25", "0.29") == graded,
        "{kind}: replay in a moved project must render the same pixels");
}

#[test]
fn owned_lut_round_trips_adjustment() { owned_lut_round_trip("adjustment"); }

#[test]
fn owned_lut_round_trips_clip() { owned_lut_round_trip("clip"); }

#[test]
fn owned_lut_round_trips_image() { owned_lut_round_trip("image"); }

#[test]
fn owned_lut_rejects_escaped_paths_and_missing_copies() {
    use std::os::unix::fs::symlink;

    let fixture = Fixture::new();
    let source = r#"<timeline><track id="picture" kind="video">
        <image id="subject" start={0} end={2} src="still"
            colorGrade={{lut:{file:"./grade.cube"}}} />
        </track></timeline>"#;
    fixture.prepare(source).save(&fixture.0).unwrap();
    let applied = source_apply(&fixture, source);
    let path = applied["imported_luts"][0]["path"].as_str().unwrap();
    let printed = source_print(&fixture);
    let saved = fs::read(fixture.0.join("project.json")).unwrap();
    let reject = |source: &str| {
        fs::write(fixture.0.join("replay.tsx"), source).unwrap();
        let output = fixture.command().args([
            "source", "apply", fixture.0.to_str().unwrap(), "replay.tsx", "--json",
        ]).output().unwrap();
        assert!(!output.status.success(), "unexpected apply success: {source}");
        assert!(String::from_utf8_lossy(&output.stderr).contains("LUT"), "{output:?}");
        assert_eq!(fs::read(fixture.0.join("project.json")).unwrap(), saved);
    };

    fs::rename(fixture.0.join(path), fixture.0.join("detached.cube")).unwrap();
    reject(&printed);
    reject(&printed.replace(path, "luts/../grade.cube"));
    let other = fs::read_to_string(fixture.0.join("grade.cube")).unwrap();
    fs::write(fixture.0.join("other.cube"), format!("# distinct file\n{other}")).unwrap();
    symlink("../other.cube", fixture.0.join(path)).unwrap();
    reject(&printed);
    // An absolute spelling of a project-owned path has the same boundary.
    reject(&printed.replace(path, fixture.0.join(path).to_str().unwrap()));
    let case_alias = fixture.0.join(path.replacen("luts/", "LUTS/", 1));
    if case_alias.is_file() {
        reject(&printed.replace(path, case_alias.to_str().unwrap()));
    }
    symlink("luts", fixture.0.join("lut-alias")).unwrap();
    let directory_alias = fixture.0.join(path.replacen("luts/", "lut-alias/", 1));
    reject(&printed.replace(path, directory_alias.to_str().unwrap()));
}

#[test]
fn two_clips_share_one_owned_lut_when_replayed_from_another_directory() {
    let fixture = Fixture::new();
    let source = r#"<timeline><track id="picture" kind="video">
        <clip id="first" start={0} end={1} src="film" colorGrade={{lut:{file:"./grade.cube"}}} />
        <clip id="second" start={1} end={2} src="film" colorGrade={{lut:{file:"./grade.cube",intensity:0.5}}} />
        </track></timeline>"#;
    let base = fixture.prepare(source);
    base.save(&fixture.0).unwrap();
    let applied = source_apply(&fixture, source);
    let imports = applied["imported_luts"].as_array().unwrap();
    assert_eq!(imports.len(), 1);
    let path = imports[0]["path"].as_str().unwrap();
    assert_eq!(fs::read_dir(fixture.0.join("luts")).unwrap().count(), 1);
    let saved = Project::load(&fixture.0).unwrap();
    let printed = source_print(&fixture);
    let tree = tsx::parse(&printed).unwrap();
    for item in &tree.root.children[0].children {
        assert_eq!(item.props["colorGrade"]["lut"]["file"], path);
    }

    let authoring = Fixture::new();
    let replay = authoring.0.join("replay.tsx");
    fs::write(&replay, printed.lines().filter(|line| !line.starts_with("// plastic:rev "))
        .collect::<Vec<_>>().join("\n")).unwrap();
    base.save(&fixture.0).unwrap();
    let applied = fixture.cli(&["source", "apply", fixture.0.to_str().unwrap(), replay.to_str().unwrap(), "--json"]);
    assert_eq!(applied["applied"], true, "{applied}");
    assert_eq!(Project::load(&fixture.0).unwrap().tracks, saved.tracks);
    assert_eq!(fs::read_dir(fixture.0.join("luts")).unwrap().count(), 1);
}

#[test]
fn evaluated_track_metadata_replays_as_literal_data() {
    let fixture = Fixture::new();
    let source = r#"export default <timeline><track id="lane" kind="video"
        editorMemo={{["__proto__"]: {text:"own property"}}}
        {...{["__proto__"]: "top-level", "editor note": "\"} </track> {",
            "mémo": ["a\\b", "\n", "&quot;"]}}>
        <image id="picture" src="still" start={0} end={2}/>
        </track></timeline>"#;
    let base = fixture.prepare(source);
    base.save(&fixture.0).unwrap();
    fs::write(fixture.0.join("authored.tsx"), source).unwrap();
    let applied = fixture.cli(&["source", "apply", fixture.0.to_str().unwrap(), "authored.tsx", "--eval", "--json"]);
    assert_eq!(applied["applied"], true, "{applied}");
    let expected = BTreeMap::from([
        ("__proto__".into(), serde_json::json!("top-level")),
        ("editorMemo".into(), serde_json::json!({"__proto__": {"text": "own property"}})),
        ("editor note".into(), serde_json::json!("\"} </track> {")),
        ("mémo".into(), serde_json::json!(["a\\b", "\n", "&quot;"])),
    ]);
    assert_eq!(Project::load(&fixture.0).unwrap().tracks[0].unsupported, expected);
    let printed = source_print(&fixture);
    let tree = tsx::parse(&printed).unwrap();
    assert_eq!(tree.root.children.len(), 1);
    assert_eq!(tree.root.children[0].children.len(), 1);
    let evaluated = tsx::eval_tree(Path::new(ROOT), None, Some(&printed)).unwrap();
    assert_eq!(evaluated.root.children[0].props, tree.root.children[0].props);
    replay(&fixture, &base, &printed);
    assert_eq!(Project::load(&fixture.0).unwrap().tracks[0].unsupported, expected);
    assert!(tsx::parse(r#"<timeline><track {...compute()} /></timeline>"#).is_err());
}

#[test]
fn track_metadata_survives_split_merge_and_undo() {
    use plastic_core::{history, merge, ops::{self, Op}};

    let fixture = Fixture::new();
    let source = r#"<timeline><track id="lane" kind="video" editorMemo="original" editorFlag>
        <image id="picture" src="still" start={0} end={2}/>
        </track></timeline>"#;
    fixture.prepare(source).save(&fixture.0).unwrap();
    source_apply(&fixture, source);
    let base = Project::load(&fixture.0).unwrap();
    let mut editor = base.clone();
    ops::apply(&mut editor, &Op::Split { item: "picture".into(), at: Time::from_millis(1000) }).unwrap();
    assert_eq!(editor.tracks[0].items.len(), 2);
    assert_eq!(editor.tracks[0].unsupported, base.tracks[0].unsupported);
    history::save_with_history(&editor, &fixture.0, "split").unwrap();
    assert_eq!(Project::load(&fixture.0).unwrap(), editor);
    assert_eq!(history::undo(&fixture.0, None).unwrap(), base);
    assert_eq!(Project::load(&fixture.0).unwrap(), base);

    editor.tracks[0].unsupported.insert("editorMemo".into(), "edited".into());
    let mut file = base.clone();
    file.tracks[0].unsupported.remove("editorFlag");
    file.tracks[0].unsupported.insert("reviewed".into(), Value::Bool(true));
    let expected = BTreeMap::from([
        ("editorMemo".into(), "edited".into()),
        ("reviewed".into(), Value::Bool(true)),
    ]);
    let merged = merge::merge(&base, &editor, &file);
    assert!(merged.conflicts.is_empty());
    assert_eq!(merged.project.tracks[0].unsupported, expected);
    let applied = tsx::apply(Some(&base), &editor, tsx::print(&file, "test"), &fixture.0, false).unwrap();
    assert!(applied.conflicts.is_empty());
    assert_eq!(applied.project.tracks[0].unsupported, expected);
    assert_eq!(applied.project.tracks[0].items, editor.tracks[0].items);
}

#[test]
fn unknown_track_attributes_survive_source_save_and_replay() {
    let fixture = Fixture::new();
    let source = r#"<timeline><track id="lane" kind="video" META>
        <image id="picture" src="still" start={0} end={2}/>
        </track></timeline>"#;
    let authored = source.replace("META",
        r#"editorMemo={{text:"keep",marks:[1,null,false]}} data-custom="label" editorFlag"#);
    let base = fixture.prepare(&authored);
    base.save(&fixture.0).unwrap();
    source_apply(&fixture, &source.replace("META", ""));
    let control = render_rgb(&fixture, "control.mp4", "0.25", "0.29");
    source_apply(&fixture, &authored);
    let expected = BTreeMap::from([
        ("editorMemo".into(), serde_json::json!({"text":"keep","marks":[1,null,false]})),
        ("data-custom".into(), serde_json::json!("label")),
        ("editorFlag".into(), Value::Bool(true)),
    ]);
    assert_eq!(Project::load(&fixture.0).unwrap().tracks[0].unsupported, expected);
    let printed = source_print(&fixture);
    let tree = tsx::parse(&printed).unwrap();
    for (key, value) in &expected {
        assert_eq!(tree.root.children[0].props.get(key), Some(value), "{key}");
    }
    replay(&fixture, &base, &printed);
    assert_eq!(Project::load(&fixture.0).unwrap().tracks[0].unsupported, expected);
    assert!(render_rgb(&fixture, "replayed.mp4", "0.25", "0.29") == control,
        "unknown track metadata must not change the pixels");
}

#[test]
fn tsx_caption_foreground_alpha_applies_to_text_and_spoken_words() {
    let fixture = Fixture::new();
    let source = r#"<timeline><track id="captions" kind="caption">
      <caption id="caption" start={0} end={1} captionPresetId="classic" captionPosition="center"
        captionFontSize={300} captionText="AA BB"
        captionWordTimings={[{word:"AA",start:0,end:0.5},{word:"BB",start:0.5,end:1}]}
        captionTextColor="TEXT_COLOR" captionHighlightColor="WORD_COLOR" />
      </track></timeline>"#;
    fixture.prepare(source).save(&fixture.0).unwrap();
    let render = |file, text, spoken| {
        source_apply(&fixture, &source.replace("TEXT_COLOR", text).replace("WORD_COLOR", spoken));
        let frame = render_rgb(&fixture, file, "0.25", "0.29");
        let pixels = frame.as_chunks::<3>().0;
        let peak = |channel: usize| pixels.iter().map(|p| p[channel]).max().unwrap();
        (peak(0), peak(1))
    };
    let (red, green) = render("opaque.mp4", "#ff0000", "#00ff00");
    assert!(red > 230 && green > 230, "opaque reference: {red}, {green}");
    let (red, green) = render("alpha.mp4", "#ff000080", "rgba(0, 255, 0, 0.25)");
    assert!((112..=144).contains(&red), "ordinary text must be half red: {red}");
    assert!((52..=78).contains(&green), "spoken word must be quarter green: {green}");
    let (red, green) = render("transparent.mp4", "#f000", "#0f00");
    assert!(red < 10 && green < 10, "transparent fills must disappear: {red}, {green}");
}

#[test]
fn tsx_caption_alpha_composites_over_the_box_before_item_opacity() {
    let fixture = Fixture::new();
    let source = r##"<timeline><track id="captions" kind="caption">
      <caption id="caption" start={0} end={1} captionPresetId="classic" captionPosition="center"
        captionFontSize={300} captionText="AA BB" opacity={0.5}
        captionWordTimings={[{word:"AA",start:0,end:0.5},{word:"BB",start:0.5,end:1}]}
        captionTextColor="#ff000080" captionHighlightColor="#00ff0040"
        captionBackgroundColor="#0000ff" captionBackgroundOpacity={0.5} />
      </track></timeline>"##;
    fixture.prepare(source).save(&fixture.0).unwrap();
    source_apply(&fixture, source);
    let frame = render_rgb(&fixture, "box.mp4", "0.25", "0.29");
    let contains = |expected: [u8; 3]| frame.as_chunks::<3>().0.iter()
        .filter(|p| p.iter().zip(expected).all(|(a, b)| a.abs_diff(b) <= 8)).count() > 20;
    assert!(contains([0, 0, 64]), "half-alpha blue box at half item opacity");
    assert!(contains([64, 0, 32]), "half-alpha red over the box, then half item opacity");
    assert!(contains([0, 32, 48]), "quarter-alpha green over the box, then half item opacity");
}

const READY_CACHE: &str = "bundle.bundle/cache/mattes/385fcd6760f6432fcdc51c5f995ea61a31d5bbab";

fn ready_bundle_matte(fixture: &Fixture, kind: &str, setting: &str) -> Project {
    use serde_json::json;
    const CACHE: &str = READY_CACHE;
    let uri_root = format!("{}cache/synthetic/mattes", plastic_core::format_ids::MEDIA_SCHEME);
    fs::create_dir(fixture.0.join("tools")).unwrap();
    std::os::unix::fs::symlink(Path::new(ROOT).join("tools/code-render"), fixture.0.join("tools/code-render")).unwrap();
    std::os::unix::fs::symlink(Path::new(ROOT).join("tools/format-ids.mjs"), fixture.0.join("tools/format-ids.mjs")).unwrap();
    std::os::unix::fs::symlink(Path::new(ROOT).join("assets"), fixture.0.join("assets")).unwrap();
    fs::create_dir_all(fixture.0.join(CACHE)).unwrap();
    fs::create_dir(fixture.0.join("bundle.bundle/media")).unwrap();
    fixture.png("bundle.bundle/media/foreground.png", WIDTH, HEIGHT, |_, _| [255, 0, 0]);
    fixture.png("bundle.bundle/media/background.png", WIDTH, HEIGHT, |_, _| [0, 0, 255]);
    fixture.png(&format!("{CACHE}/mask.png"), WIDTH, HEIGHT, |x, _| if x < WIDTH / 2 { [255; 3] } else { [0; 3] });
    let source_name = if kind == "video" {
        fixture.ffmpeg(&[
            "-loop", "1", "-framerate", "24", "-i", "bundle.bundle/media/foreground.png",
            "-t", "2", "-c:v", "libx264", "-threads", "1", "-pix_fmt", "yuv420p",
            "bundle.bundle/media/foreground.mp4",
        ]);
        fixture.ffmpeg(&[
            "-loop", "1", "-framerate", "24", "-i", &format!("{CACHE}/mask.png"),
            "-vf", "negate=enable='gte(t,0.5)'", "-t", "1",
            "-c:v", "libx264", "-threads", "1", "-pix_fmt", "yuv420p", &format!("{CACHE}/mask.mp4"),
        ]);
        "foreground.mp4"
    } else {
        "foreground.png"
    };
    let mut foreground = json!({
        "id":"fg", "trackId":"picture", "type":kind, "mediaItemId":"synthetic",
        "startTime":0, "endTime":2, "trimStart":0, "trimEnd":2, "muted":true
    });
    foreground[setting] = if kind == "video" {
        json!({"enabled":true,"status":"ready","matteVideoPath":format!("{uri_root}/mask.mp4"),
            "sourceRange":{"startTime":0.5,"endTime":1.5}})
    } else {
        foreground.as_object_mut().unwrap().remove("muted");
        json!({"enabled":true,"status":"ready","matteImageUrl":format!("{uri_root}/mask.png")})
    };
    let document = json!({
        "format":plastic_core::format_ids::BUNDLE_FORMAT, "version":1,
        "media":[
            {"mediaId":"synthetic","nativePath":format!("media/{source_name}"),"ownedByBundle":true},
            {"mediaId":"under","nativePath":"media/background.png","ownedByBundle":true}
        ],
        "project":{"id":"synthetic-project","name":"Synthetic matte fixture","aspectRatio":"16:9",
            "media":[
                {"id":"synthetic","data":{"type":kind,"fileName":source_name,"width":WIDTH,"height":HEIGHT,
                    "duration":2,"frameRate":24,"hasAudio":false}},
                {"id":"under","data":{"type":"image","fileName":"background.png","width":WIDTH,"height":HEIGHT}}
            ],
            "tracks":[
                {"id":"picture","name":"Foreground","type":"video","order":0},
                {"id":"underlay","name":"Underlay","type":"video","order":1}
            ],
            "timelineItems":[foreground,
                {"id":"bg","trackId":"underlay","type":"image","mediaItemId":"under","startTime":0,"endTime":2}]
        }
    });
    let bundle = fixture.0.join("bundle.bundle");
    fs::write(bundle.join("project.json"), document.to_string()).unwrap();
    let project = plastic_core::bundle::import_bundle(&bundle).unwrap().project;
    project.save(&fixture.0).unwrap();
    project
}

fn render_ready_matte(fixture: &Fixture, name: &str, from: &str, to: &str) -> Vec<u8> {
    // No Vision helper exists here. Ready assets must suffice on their own.
    let mut command = fixture.command();
    command.env("PLASTIC_HOME", &fixture.0);
    render_rgb_using(fixture, command, name, from, to)
}

#[test]
fn tsx_missing_or_short_ready_mask_uses_local_vision() {
    let fixture = Fixture::new();
    ready_bundle_matte(&fixture, "video", "backgroundRemoval");
    let ready = fixture.0.join(READY_CACHE).join("mask.mp4");
    fixture.ffmpeg(&[
        "-i", &format!("{READY_CACHE}/mask.mp4"), "-frames:v", "12",
        "-c:v", "libx264", "-threads", "1", &format!("{READY_CACHE}/short.mp4"),
    ]);
    fs::rename(fixture.0.join(READY_CACHE).join("short.mp4"), &ready).unwrap();
    let helper = fixture.0.join("tools/matte");
    fs::create_dir_all(&helper).unwrap();
    // Deterministic Vision worker: the ready video keeps the left half; this worker keeps the top.
    fs::write(helper.join("matte.swift"), r#"
import Foundation
let a = CommandLine.arguments
let from = Double(a[2])!, to = Double(a[3])!, w = Int(a[4])!, h = Int(a[5])!
let count = Int(((to - from) * 24).rounded())
let frame = Data(repeating: 255, count: w * (h / 2)) + Data(repeating: 0, count: w * (h / 2))
for _ in 0..<count { FileHandle.standardOutput.write(frame) }
FileHandle.standardError.write(Data("first \(from) frames \(count)\n".utf8))
"#).unwrap();
    let mut preview = ready_matte_preview(&fixture);
    let check = |preview: &mut Frames, frame, from, to, expected: [[u8; 3]; 2]| {
        let exported = render_ready_matte(&fixture, "fallback.mp4", from, to);
        let preview = preview.render(frame).unwrap();
        for ((x, y), expected) in [(290, 30), (30, 150)].into_iter().zip(expected) {
            let actual = pixel_at(&exported, x, y);
            assert!(actual.iter().zip(expected).all(|(a, b)| a.abs_diff(b) < 25),
                "export frame {frame} at ({x}, {y}): {actual:?}, expected {expected:?}");
            let preview = &preview.as_chunks::<4>().0[y * WIDTH as usize + x][..3];
            assert!(preview.iter().zip(actual).all(|(a, b)| a.abs_diff(b) < 18),
                "preview frame {frame} at ({x}, {y}): {preview:?}, export {actual:?}");
        }
    };
    let (red, blue) = ([255, 0, 0], [0, 0, 255]);
    check(&mut preview, 18, "0.75", "0.79", [blue, red]);
    // The first frame past coverage must not reuse the last ready mask.
    check(&mut preview, 24, "1", "1.04", [red, blue]);
    fs::remove_file(ready).unwrap();
    check(&mut preview, 18, "0.75", "0.79", [red, blue]);
}

#[test]
fn tsx_smaller_ready_masks_interpolate_at_source_pixels() {
    for kind in ["video", "image"] {
        let fixture = Fixture::new();
        let mut project = ready_bundle_matte(&fixture, kind, "backgroundRemoval");
        fixture.png("bundle.bundle/cache/small mask.png", 2, 2,
            |x, _| if x == 0 { [255; 3] } else { [0; 3] });
        let (key, path) = if kind == "video" {
            fixture.ffmpeg(&[
                "-loop", "1", "-framerate", "24", "-i", "bundle.bundle/cache/small mask.png",
                "-t", "1", "-c:v", "libx264", "-threads", "1", "-pix_fmt", "yuv420p",
                "bundle.bundle/cache/small-mask.mp4",
            ]);
            ("matteVideoPath", "cache/small-mask.mp4")
        } else {
            ("matteImageUrl", "cache/small mask.png")
        };
        let look = match &mut project.tracks[0].items[0].content {
            Content::Video { look, .. } | Content::Image { look, .. } => look,
            _ => unreachable!(),
        };
        look.source_mattes.as_mut().unwrap().background_removal.as_mut().unwrap()[key] = path.into();
        project.save(&fixture.0).unwrap();
        let frame = render_ready_matte(&fixture, "small.mp4", "0.75", "0.79");
        for (x, expected) in [(120, [190, 0, 65]), (200, [63, 0, 192]), (30, [255, 0, 0]), (290, [0, 0, 255])] {
            let pixel = pixel_at(&frame, x, 90);
            assert!(pixel.iter().zip(expected).all(|(a, b)| a.abs_diff(b) < 30),
                "{kind} mask at x={x}: {pixel:?}, expected {expected:?}");
        }
    }
}

#[test]
fn tsx_bundle_ready_background_masks_round_trip() {
    let red = |[r, g, b]: [u8; 3]| r > 215 && g < 25 && b < 25;
    let blue = |[r, g, b]: [u8; 3]| r < 25 && g < 25 && b > 215;
    let check = |frame: &[u8], left_red: bool, right_red: bool| {
        for (x, expected_red) in [(30, left_red), (290, right_red)] {
            let px = pixel_at(frame, x, 90);
            assert!(if expected_red { red(px) } else { blue(px) }, "pixel at x={x}: {px:?}, expected red={expected_red}");
        }
    };
    for kind in ["video", "image"] {
        let fixture = Fixture::new();
        let project = ready_bundle_matte(&fixture, kind, "backgroundRemoval");
        let printed = source_print(&fixture);
        let key = if kind == "video" { "matteVideoPath" } else { "matteImageUrl" };
        let track = &tsx::parse(&printed).unwrap().root.children[0];
        let uri = track.children[0].props["backgroundRemoval"][key].as_str().unwrap();
        assert!(uri.starts_with(&format!("{}cache/synthetic/mattes/", plastic_core::format_ids::MEDIA_SCHEME)));
        let early = render_ready_matte(&fixture, "first.mp4", "0.75", "0.79");
        check(&early, true, false);
        let mut base = project;
        base.tracks.clear();
        replay(&fixture, &base, &printed);
        assert!(render_ready_matte(&fixture, "replayed.mp4", "0.75", "0.79") == early,
            "printed background removal must render the same pixels after replay");
        if kind == "video" {
            check(&render_ready_matte(&fixture, "before.mp4", "0.25", "0.29"), true, true);
            check(&render_ready_matte(&fixture, "later.mp4", "1.25", "1.29"), false, true);
        }
    }
}

fn ready_subject_timeline(fixture: &Fixture, track_kind: &str) -> (Project, String) {
    let base = ready_bundle_matte(fixture, "video", "subjectOcclusion");
    let mut source = source_print(fixture);
    source.insert_str(source.find("<track").unwrap(),
        &format!("<track id=\"overlay\" kind=\"{track_kind}\">OVERLAY</track>\n  "));
    (base, source)
}

fn ready_matte_preview(fixture: &Fixture) -> Frames {
    let project = Project::load(&fixture.0).unwrap();
    let mut preview = Frames::new(Arc::new(project), &fixture.0, WIDTH, HEIGHT).unwrap();
    preview.use_preview_code_renderer(&fixture.0, fixture.0.join("preview")).unwrap();
    preview
}

#[test]
fn tsx_bundle_ready_subject_mask_occludes_caption() {
    let fixture = Fixture::new();
    let (base, source) = ready_subject_timeline(&fixture, "caption");
    let caption = r##"<caption id="title" start={0} end={2} captionPresetId="subtitle"
        captionPosition="center" captionText="MMMM" captionFontSize={340} captionTextColor="#ffffff"
        captionComposition={{mode:"MODE",fallback:"FALLBACK"}} />"##;
    let set = |mode, fallback| replay(&fixture, &base, &source.replace("OVERLAY",
        &caption.replace("MODE", mode).replace("FALLBACK", fallback)));
    let sides = |rgb: &[u8]| {
        let mut count = [0_usize; 2];
        for (i, px) in rgb.as_chunks::<3>().0.iter().enumerate() {
            if px.iter().all(|&c| c > 200) {
                count[usize::from(i % WIDTH as usize >= WIDTH as usize / 2)] += 1;
            }
        }
        count
    };
    set("front", "hide");
    let unoccluded = render_ready_matte(&fixture, "front.mp4", "0.75", "0.79");
    let [left, right] = sides(&unoccluded);
    assert!(left > 150 && right > 150, "front must draw on both sides: {left}, {right}");

    set("behind-subject", "hide");
    let early = render_ready_matte(&fixture, "early.mp4", "0.75", "0.79");
    let [left, right] = sides(&early);
    assert!(left < 10 && right > 150, "first mask keeps the left subject: {left}, {right}");
    let later = render_ready_matte(&fixture, "later.mp4", "1.25", "1.29");
    let [left, right] = sides(&later);
    assert!(left > 150 && right < 10, "later mask keeps the right subject: {left}, {right}");
    for frame in [&early, &later] {
        let [r, g, b] = pixel_at(frame, 30, 20);
        assert!(r > 215 && g < 25 && b < 25, "subject mask must keep the original clip background");
    }
    assert_eq!(sides(&render_ready_matte(&fixture, "hide.mp4", "0.25", "0.29")), [0, 0]);
    let preview_sides = |preview: &mut Frames, frame| {
        let rgb: Vec<_> = preview.render(frame).unwrap().as_chunks::<4>().0.iter()
            .flat_map(|p| p[..3].iter().copied()).collect();
        sides(&rgb)
    };
    let mut preview = ready_matte_preview(&fixture);
    assert_eq!(preview_sides(&mut preview, 6), [0, 0]);
    for (frame, hidden) in [(18, 0), (30, 1)] {
        let pixels = preview_sides(&mut preview, frame);
        assert!(pixels[hidden] < 10 && pixels[1 - hidden] > 150,
            "preview at frame {frame} must occlude the same side as export: {pixels:?}");
    }
    set("behind-subject", "front");
    let [left, right] = sides(&render_ready_matte(&fixture, "fallback.mp4", "0.25", "0.29"));
    assert!(left > 150 && right > 150, "front fallback must draw on both sides");
    let pixels = preview_sides(&mut ready_matte_preview(&fixture), 6);
    assert!(pixels.into_iter().all(|n| n > 150), "preview must show the same front fallback: {pixels:?}");
}

#[test]
fn tsx_bundle_ready_headline_keeps_supporting_lines_in_front() {
    let fixture = Fixture::new();
    let (base, source) = ready_subject_timeline(&fixture, "caption");
    fixture.ffmpeg(&[
        "-f", "lavfi", "-i", "color=white:s=2x2:r=24:d=1",
        "-c:v", "libx264", "-threads", "1", "-pix_fmt", "yuv420p",
        &format!("{READY_CACHE}/white.mp4"),
    ]);
    let caption = r##"<caption id="title" start={0} end={2} captionPresetId="hero-world-wall"
        captionPosition="center" captionText="A HORIZON Z" captionFontSize={300}
        captionTextColor="#ffff00" captionShadowColor="transparent" COMPOSITION />"##;
    let source = source.replace("/mask.mp4", "/white.mp4");
    let set = |composition| replay(&fixture, &base, &source.replace("OVERLAY", &caption.replace("COMPOSITION", composition)));
    let yellow = |rgb: &[u8]| [0..35, 50..100, 109..155].map(|band| {
        rgb.as_chunks::<3>().0.as_chunks::<{ WIDTH as usize }>().0.iter().enumerate()
            .filter(|(row, _)| band.contains(row)).flat_map(|(_, row)| row)
            .filter(|p| p[0] > 180 && p[1] > 180 && p[2] < 70).count()
    });
    set("");
    let front = yellow(&render_ready_matte(&fixture, "headline-front.mp4", "0.75", "0.79"));
    assert!(front[0] > 50 && front[1] > 1000 && front[2] > 40, "reference lines: {front:?}");
    set(r#"captionComposition={{mode:"behind-subject",fallback:"front"}}"#);
    let behind = yellow(&render_ready_matte(&fixture, "headline-behind.mp4", "0.75", "0.79"));
    let check_depth = |[top, middle, bottom]: [usize; 3]| {
        assert!(top > front[0] / 2 && middle < 10 && bottom > front[2] / 2,
            "only the main line must be occluded: {:?}", [top, middle, bottom]);
    };
    check_depth(behind);
    let mut preview = ready_matte_preview(&fixture);
    let rgb: Vec<_> = preview.render(18).unwrap().as_chunks::<4>().0.iter()
        .flat_map(|p| p[..3].iter().copied()).collect();
    let preview = yellow(&rgb);
    check_depth(preview);
}

#[test]
fn tsx_bundle_ready_subject_mask_occludes_code() {
    use plastic_render::export::CodeFrameWorker;
    let fixture = Fixture::new();
    let (base, source) = ready_subject_timeline(&fixture, "video");
    let code = r##"<code id="graphic" start={0} end={2}
        captionComposition={{mode:"behind-subject",fallback:"hide"}}
        codeComposition={{width:320,height:180,source:"export default ({width,height}) => <div style={{width,height,background:'#00ff00'}} />"}} />"##;
    replay(&fixture, &base, &source.replace("OVERLAY", code));
    let color = |[r, g, b]: [u8; 3]| {
        if r > 200 && g < 60 && b < 60 { "red" }
        else if g > 200 && r < 60 && b < 60 { "green" }
        else { "other" }
    };
    let mut preview = ready_matte_preview(&fixture);
    let mut worker = CodeFrameWorker::default();
    let mut check = |preview: &mut Frames, frame, from, to, expected| {
        for job in preview.missing_code_jobs(frame).unwrap() {
            worker.render_preview(&job, &fixture.0, &Default::default()).unwrap();
        }
        let exported = render_ready_matte(&fixture, "code.mp4", from, to);
        assert_eq!([30, 290].map(|x| color(pixel_at(&exported, x, 90))), expected);
        let pixels = preview.render(frame).unwrap().as_chunks::<4>().0;
        assert_eq!([30, 290].map(|x| color(pixels[90 * WIDTH as usize + x][..3].try_into().unwrap())), expected);
    };
    check(&mut preview, 6, "0.25", "0.29", ["red", "red"]);
    check(&mut preview, 18, "0.75", "0.79", ["red", "green"]);
    check(&mut preview, 30, "1.25", "1.29", ["green", "red"]);
    replay(&fixture, &base, &source.replace("OVERLAY", &code.replace("\"hide\"", "\"front\"")));
    preview.set_project(Arc::new(Project::load(&fixture.0).unwrap()));
    check(&mut preview, 6, "0.25", "0.29", ["green", "green"]);
}

#[test]
fn tsx_text_caption_composition_is_inert_with_a_ready_subject_mask() {
    let fixture = Fixture::new();
    let (base, source) = ready_subject_timeline(&fixture, "video");
    let overlay = r##"<text id="title" start={0} end={2}
        textContent="MMMM" fontSize={340} color="#ffffff" COMPOSITION />"##;
    let render = |name, from, to| render_ready_matte(&fixture, name, from, to);
    replay(&fixture, &base, &source.replace("OVERLAY", &overlay.replace("COMPOSITION", "")));
    let front = render("bare-ready.mp4", "0.75", "0.79");
    let outside = render("bare-outside.mp4", "0.25", "0.29");
    assert!(white_pixel_count(&front) > 300 && white_pixel_count(&outside) > 300);
    let mut preview = ready_matte_preview(&fixture);
    let expected = [6, 18].map(|frame| preview.render(frame).unwrap().to_vec());
    for (mode, fallback) in [("front", "hide"), ("behind-subject", "front"), ("behind-subject", "hide")] {
        let composition = serde_json::json!({"mode":mode,"fallback":fallback});
        let overlay = overlay.replace("COMPOSITION", &format!("captionComposition={{{composition}}}"));
        replay(&fixture, &base, &source.replace("OVERLAY", &overlay));
        let printed = source_print(&fixture);
        let tree = tsx::parse(&printed).unwrap();
        assert_eq!(tree.root.children[0].children[0].props["captionComposition"], composition);
        replay(&fixture, &base, &printed);
        assert!(render("ready.mp4", "0.75", "0.79") == front, "plain text must remain in front with ready mask");
        assert!(render("outside.mp4", "0.25", "0.29") == outside, "fallback must not hide plain text");
        preview.set_project(Arc::new(Project::load(&fixture.0).unwrap()));
        for (frame, expected) in [6, 18].into_iter().zip(&expected) {
            assert!(preview.render(frame).unwrap() == expected, "plain text preview must stay unchanged at frame {frame}");
        }
    }
}

#[test]
fn limited_tsx_witnesses_do_not_certify_full_parity() {
    let ledger: Vec<Value> = serde_json::from_str(include_str!("../../../parity/obligations/tsx.json")).unwrap();
    let required = [
        ("tsx.clip.backgroundRemoval", "tsx_bundle_ready_background_masks_round_trip"),
        ("tsx.clip.subjectOcclusion", "tsx_bundle_ready_subject_mask_occludes_caption"),
        ("tsx.image.backgroundRemoval", "tsx_bundle_ready_background_masks_round_trip"),
        ("tsx.text.captionComposition", "tsx_text_caption_composition_is_inert_with_a_ready_subject_mask"),
        ("tsx.text.captionComposition.fallback", "tsx_text_caption_composition_is_inert_with_a_ready_subject_mask"),
        ("tsx.text.captionComposition.mode", "tsx_text_caption_composition_is_inert_with_a_ready_subject_mask"),
    ];
    for (id, witness) in required {
        let row = ledger.iter().find(|row| row["id"] == id).unwrap();
        let witness = format!("cargo:plastic-cli::parity_tsx_render::{witness}");
        if row["status"] == "verified" {
            assert!(row["verifiers"].as_array().unwrap().iter().any(|v| v["id"] == witness),
                "{id} needs a ready the reference editor mask witness");
        }
    }
}

#[test]
fn tsx_text_caption_composition_replays_without_changing_pixels() {
    let fixture = Fixture::new();
    let overlay = r##"<timeline><track id="titles"><text id="title" start={0} end={2}
        textContent="WIDE" fontSize={320} color="#ffffff" COMPOSITION /></track>
        <track id="footage"><clip id="subject" src="film" start={0} end={2} muted /></track></timeline>"##;
    let base = fixture.prepare(overlay);
    base.save(&fixture.0).unwrap();
    source_apply(&fixture, &overlay.replace("COMPOSITION", ""));
    let expected = render_rgb(&fixture, "plain.mp4", "0.5", "0.54");
    assert!(white_pixel_count(&expected) > 150, "the title must be visible");
    for (mode, fallback) in [("front", "front"), ("front", "hide"), ("behind-subject", "hide"), ("behind-subject", "front")] {
        let composition = serde_json::json!({"mode":mode,"fallback":fallback});
        base.save(&fixture.0).unwrap();
        let input = overlay.replace("COMPOSITION", &format!("captionComposition={{{composition}}}"));
        source_apply(&fixture, &input);
        let printed = source_print(&fixture);
        let tree = tsx::parse(&printed).unwrap();
        assert_eq!(tree.root.children[0].children[0].props["captionComposition"], composition);
        replay(&fixture, &base, &printed);
        let tree = tsx::parse(&source_print(&fixture)).unwrap();
        assert_eq!(tree.root.children[0].children[0].props["captionComposition"], composition);
        assert_eq!(render_rgb(&fixture, "composition.mp4", "0.5", "0.54"), expected,
            "The reference editor does not apply {mode}/{fallback} to plain text");
    }
}

#[test]
fn tsx_caption_segment_ids_survive_replay_without_changing_pixels() {
    const SECOND_FROM: &str = "1.42";
    const SECOND_TO: &str = "1.46";
    let fixture = Fixture::new();
    let source = r#"<timeline><track id="captions" kind="caption">
      <caption id="caption" start={0} end={2} captionFontSize={240} captionPosition="center"
        captionSegments={[
          {id:"first-authored",text:"HI",startTime:0.25,endTime:0.75},
          {id:"s2",text:"WIDE",startTime:1,endTime:1.5},
          {text:"LAST",startTime:1.75,endTime:2}
        ]} />
      </track></timeline>"#;
    let base = fixture.prepare(source);
    base.save(&fixture.0).unwrap();
    let no_ids = source.replace(r#"id:"first-authored","#, "").replace(r#"id:"s2","#, "");
    source_apply(&fixture, &no_ids);
    let plain = render_rgb(&fixture, "no-authored-ids.mp4", SECOND_FROM, SECOND_TO);
    source_apply(&fixture, source);
    let assert_ids = |printed: &str| {
        let tree = tsx::parse(printed).unwrap();
        let segments = &tree.root.children[0].children[0].props["captionSegments"];
        assert_eq!(segments[0]["id"], "first-authored");
        assert_eq!(segments[1]["id"], "s2");
        let generated = segments[2]["id"].as_str().expect("every printed segment needs an ID");
        assert!(!generated.is_empty() && generated != "s2" && generated != "first-authored");
    };
    let printed = source_print(&fixture);
    assert_ids(&printed);
    let first = render_rgb(&fixture, "first.mp4", "0.5", "0.54");
    let second = render_rgb(&fixture, "second.mp4", SECOND_FROM, SECOND_TO);
    assert!(second == plain, "authoring segment IDs must not change pixels");
    let bright = |rgb: &[u8]| rgb.as_chunks::<3>().0.iter().filter(|px| px.iter().any(|&sample| sample > 100)).count();
    let pixels = bright(&first);
    assert!(pixels > 100 && bright(&second) > pixels * 2,
        "HI and WIDE must appear in their separate time spans");
    replay(&fixture, &base, &printed);
    assert_ids(&source_print(&fixture));
    assert_eq!(render_rgb(&fixture, "replay-first.mp4", "0.5", "0.54"), first);
    assert!(render_rgb(&fixture, "replay-second.mp4", SECOND_FROM, SECOND_TO) == second);

    let dir = fixture.0.to_str().unwrap();
    let edit = |op: plastic_core::ops::Op| {
        fs::write(fixture.0.join("ops.json"), serde_json::to_vec(&[op]).unwrap()).unwrap();
        assert_eq!(fixture.cli(&["edit", dir, "--ops", "ops.json", "--json"])["saved"], true);
    };
    edit(plastic_core::ops::Op::TrimStart { item: "caption".into(), start: Time::from_millis(900) });
    let tree = tsx::parse(&source_print(&fixture)).unwrap();
    let segments = tree.root.children[0].children[0].props["captionSegments"].as_array().unwrap();
    assert_eq!(segments.len(), 2);
    assert_eq!(segments[0]["id"], "s2");
    fixture.cli(&["undo", dir, "--json"]);
    assert_ids(&source_print(&fixture));

    edit(plastic_core::ops::Op::Split { item: "caption".into(), at: Time::from_millis(1250) });
    let tree = tsx::parse(&source_print(&fixture)).unwrap();
    let items = &tree.root.children[0].children;
    assert_eq!(items.len(), 2);
    let left = items[0].props["captionSegments"].as_array().unwrap();
    let right = items[1].props["captionSegments"].as_array().unwrap();
    assert_eq!((left.len(), right.len()), (2, 2));
    assert_eq!(left[0]["id"], "first-authored");
    assert_eq!(left[1]["id"], "s2");
    assert_eq!(right[0]["id"], "s2");
    assert_eq!(left[1]["endTime"], 1.25);
    assert_eq!(right[0]["startTime"], 1.25);
    // The right half restarts its entrance animation at the split point.
    assert!(render_rgb(&fixture, "split-second.mp4", SECOND_FROM, SECOND_TO) == second,
        "the right half must still paint the second segment after its entrance");
    fixture.cli(&["undo", dir, "--json"]);
    let restored = tsx::parse(&source_print(&fixture)).unwrap();
    assert_eq!(restored.root.children[0].children.len(), 1);
    assert_ids(&source_print(&fixture));
}

#[test]
fn match_cut_kit_renders_cuts_music_break_and_black_tail() {
    use std::fmt::Write as _;

    let fixture = Fixture::new();
    let mut base = fixture.prepare("");
    base.canvas = Canvas { width: 160, height: 120, fps: FPS, sample_rate: RATE };
    let dir = fixture.0.to_str().unwrap();
    base.save(&fixture.0).unwrap();

    // Read the installed contract at runtime. No prompt, asset names, or edit
    // timings from the private kit are copied into this fixture.
    let hues = ["red", "lime", "blue", "yellow"];
    let installed = fixture.cli(&[
        "recipes", "run", "match-cut-sfx-edit", "--project", dir,
        "--input", "media=red,lime,blue,yellow", "--input", "soundtrack=music",
        "--input", "effects={}", "--json",
    ]);
    assert_eq!(installed["recipe"], "match-cut-sfx-edit");
    let kit: Value = serde_json::from_slice(&fs::read(fixture.0.join("recipe/structure.json")).unwrap()).unwrap();
    let time = |value: &Value| value.as_f64().unwrap();
    let slots = kit["slots"].as_array().unwrap();
    let breath = slots.iter().find(|slot| slot["section"] == "breath").unwrap();
    let (break_start, break_end) = (time(&breath["start"]), time(&breath["end"]));
    let black = time(&kit["blackAt"]);
    let end = time(&kit["end"]);
    let music_start = time(&kit["music"]["start"]);
    let music_end = time(&kit["music"]["end"]);
    let impact = kit["fixedSfx"].as_array().unwrap().iter()
        .find(|effect| time(&effect["start"]) >= black && time(&effect["end"]) <= end)
        .expect("the kit needs an effect over black");
    let (impact_start, impact_end) = (time(&impact["start"]), time(&impact["end"]));
    assert!(music_start < break_start && break_start < break_end && break_end < music_end);
    assert!(slots.len() > 4 && time(&slots[0]["start"]) == 0.0);
    assert!(slots.windows(2).all(|pair| pair[0]["end"] == pair[1]["start"]));
    assert_eq!(time(&slots.last().unwrap()["end"]), black);
    assert!(black < end);

    let duration = Time::from_secs_ms(end.ceil());
    for hue in hues {
        let path = format!("{hue}.mov");
        fixture.ffmpeg(&[
            "-f", "lavfi", "-i", &format!("color=c={hue}:s=160x120:r={FPS}:d={}", end.ceil()),
            "-c:v", "libx264", "-threads", "1", &path,
        ]);
        base.media.insert(hue.into(), Media {
            name: hue.into(),
            path: path.into(),
            kind: MediaKind::Video { width: 160, height: 120, duration, has_audio: false },
        });
    }
    fixture.png("black.png", 160, 120, |_, _| [0; 3]);
    // A separate tone plays through the break. Silence alone cannot prove that
    // only the soundtrack was cut.
    for (id, hz) in [("music", 200), ("effect", 600)] {
        let path = format!("{id}.wav");
        fixture.ffmpeg(&["-f", "lavfi", "-i",
            &format!("sine=frequency={hz}:sample_rate={RATE}:duration={}", end.ceil()), &path]);
        base.media.insert(id.into(), Media {
            name: id.into(), path: path.into(), kind: MediaKind::Audio { duration },
        });
    }
    base.save(&fixture.0).unwrap();

    let mut source = String::from(r#"<timeline aspect="4:3"><track id="shots">"#);
    for (index, slot) in slots.iter().enumerate() {
        let hue = hues[index % hues.len()];
        let (start, end) = (time(&slot["start"]), time(&slot["end"]));
        write!(source, r#"<clip src="{hue}" start={{{start}}} end={{{end}}} muted />"#).unwrap();
    }
    write!(source, r#"<image src="./black.png" start={{{black}}} end={{{end}}} /></track>
      <track id="music" kind="audio">
        <audio src="music" start={{{music_start}}} end={{{break_start}}} />
        <audio src="music" start={{{break_end}}} end={{{music_end}}} />
      </track>
      <track id="effects" kind="audio">
        <audio src="effect" start={{{break_start}}} end={{{break_end}}} />
        <audio src="effect" start={{{impact_start}}} end={{{impact_end}}} />
      </track>
      </timeline>"#).unwrap();
    source_apply(&fixture, &source);
    let report = fixture.cli(&[
        "render", dir, "--out", "recipe.mov", "--codec", "pro_res", "--size", "160x120",
        "--fps", "24", "--no-mattes", "--json",
    ]);
    let decode = |args: &[&str]| {
        let output = Command::new("ffmpeg").current_dir(&fixture.0)
            .args(["-nostdin", "-v", "error", "-i", "recipe.mov"]).args(args)
            .arg("pipe:1").output().unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        output.stdout
    };

    const FRAME_BYTES: usize = 160 * 120 * 3;
    let frame_at = |seconds: f64| (seconds * f64::from(FPS)).ceil() as usize;
    let black_frame = frame_at(black);
    let frames = frame_at(end);
    assert_eq!(report["stats"]["frames"], frames);
    let mut pixels = decode(&["-pix_fmt", "rgb24", "-f", "rawvideo"]);
    assert_eq!(pixels.len(), frames * FRAME_BYTES);

    let first_wrong_shot = |rgb: &[u8]| {
        let signatures = [[true, false, false], [false, true, false],
            [false, false, true], [true, true, false]];
        slots.iter().enumerate().find_map(|(index, slot)| {
            let start = frame_at(time(&slot["start"]));
            let end = frame_at(time(&slot["end"]));
            assert!(start < end, "slot {index} has no output frame");
            (start..end).find(|&frame| {
                let center = frame * FRAME_BYTES + (60 * 160 + 80) * 3;
                signatures[index % signatures.len()].iter().enumerate().any(|(c, &bright)| {
                    if bright { rgb[center + c] < 160 } else { rgb[center + c] > 50 }
                })
            })
        })
    };
    let first_non_black = |rgb: &[u8]| {
        (black_frame..frames).find(|&frame| {
            rgb[frame * FRAME_BYTES..(frame + 1) * FRAME_BYTES].iter().any(|&value| value > 4)
        })
    };
    assert_eq!(first_wrong_shot(&pixels), None, "incorrect shot at the reported frame");
    assert_eq!(first_non_black(&pixels), None, "non-black frame in the tail");

    let mut pcm = decode(&["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le"]);
    let sample_at = |seconds: f64| (seconds * f64::from(RATE)).round() as usize;
    assert_eq!(pcm.len(), 2 * frames * RATE as usize / FPS as usize);
    let (stop, resume) = (sample_at(break_start), sample_at(break_end));
    const WINDOW: usize = RATE as usize / 100;
    assert!(resume - stop > WINDOW);
    let amplitude = |pcm: &[u8], sample: usize, hz: f64| {
        let (re, im) = pcm[2 * sample..2 * (sample + WINDOW)].as_chunks::<2>().0.iter()
            .enumerate().fold((0.0, 0.0), |(re, im), (n, bytes)| {
                let v = f64::from(i16::from_le_bytes(*bytes));
                let phase = std::f64::consts::TAU * hz * n as f64 / f64::from(RATE);
                (re + v * phase.cos(), im + v * phase.sin())
            });
        2.0 * re.hypot(im) / WINDOW as f64
    };
    let first_music_leak = |pcm: &[u8]| {
        (stop..=resume - WINDOW).step_by(WINDOW).chain([resume - WINDOW])
            .find(|&sample| amplitude(pcm, sample, 200.0) > 20.0)
    };
    assert!(amplitude(&pcm, stop - WINDOW, 200.0) > 1000.0, "music before break");
    assert!(amplitude(&pcm, resume, 200.0) > 1000.0, "music after break");
    assert!(amplitude(&pcm, stop, 600.0) > 1000.0, "effect lasts through the break");
    assert_eq!(first_music_leak(&pcm), None, "soundtrack audible during the break");
    let impact = sample_at(impact_start);
    assert!(amplitude(&pcm, impact, 600.0) > 1000.0, "impact audible over black");
    assert!(amplitude(&pcm, impact, 200.0) < 20.0, "music must stop over black");

    // Prove the checks catch regressions outside the old spot samples.
    let cut = frame_at(time(&slots[2]["start"]));
    pixels.copy_within((cut - 1) * FRAME_BYTES..cut * FRAME_BYTES, cut * FRAME_BYTES);
    assert_eq!(first_wrong_shot(&pixels), Some(cut), "one-frame late cut escaped");
    let tail = (black_frame + frames) / 2;
    pixels.copy_within(0..FRAME_BYTES, tail * FRAME_BYTES);
    assert_eq!(first_non_black(&pixels), Some(tail), "one-frame tail flash escaped");
    let leak = stop + WINDOW;
    pcm.copy_within(2 * (stop - WINDOW)..2 * stop, 2 * leak);
    assert_eq!(first_music_leak(&pcm), Some(leak), "short soundtrack leak escaped");
}

fn add_person(fixture: &Fixture, base: &mut Project, video: bool) {
    // Crop of the camera view in the published editor screenshot, with magenta padding.
    fs::copy(Path::new(ROOT).join("crates/plastic-render/tests/fixtures/source-matte-person.png"),
        fixture.0.join("person.png")).unwrap();
    let (path, kind) = if video {
        fixture.ffmpeg(&[
            "-loop", "1", "-framerate", "24", "-i", "person.png", "-t", "1",
            "-c:v", "libx264", "-pix_fmt", "yuv420p", "-threads", "1", "person.mov",
        ]);
        ("person.mov", MediaKind::Video { width: WIDTH, height: HEIGHT,
            duration: Time::from_millis(1000), has_audio: false })
    } else {
        ("person.png", MediaKind::Image { width: WIDTH, height: HEIGHT })
    };
    base.media.insert("person".into(), Media { name: "person".into(), path: path.into(), kind });
}

fn pixel_at(pixels: &[u8], x: usize, y: usize) -> [u8; 3] {
    pixels.as_chunks::<3>().0[y * WIDTH as usize + x]
}

fn is_magenta([r, g, b]: [u8; 3]) -> bool {
    r > 200 && g < 60 && b > 200
}

fn background_removal_render(video: bool) {
    let fixture = Fixture::new();
    let (kind, trim) = if video { ("clip", "in={0.125} muted") } else { ("image", "") };
    let source = format!(r#"<timeline><track id="foreground">
        <{kind} id="person" src="person" start={{0}} end={{0.75}} {trim} MATTE />
      </track><track id="underlay">
        <image id="under" src="alt" start={{0}} end={{0.75}} />
      </track></timeline>"#);
    let mut base = fixture.prepare(&source);
    add_person(&fixture, &mut base, video);
    base.save(&fixture.0).unwrap();
    source_apply(&fixture, &source.replace("MATTE", ""));
    let plain = render_rgb(&fixture, "untouched.mp4", "0.125", "0.165");
    let plain_background = pixel_at(&plain, 20, 70);
    assert!(is_magenta(plain_background), "opaque reference background: {plain_background:?}");
    let flag = if video {
        "backgroundRemoval={{enabled:true,sourceRange:{startTime:0.125,endTime:0.375}}}"
    } else {
        "backgroundRemoval={{enabled:true}}"
    };
    source_apply(&fixture, &source.replace("MATTE", flag));
    let printed = source_print(&fixture);
    let tree = tsx::parse(&printed).unwrap();
    assert_eq!(tree.root.children[0].children[0].props["backgroundRemoval"]["enabled"], true);
    replay(&fixture, &base, &printed);
    let cutout = render_rgb(&fixture, "cutout.mp4", "0.125", "0.165");
    let [r, g, b] = pixel_at(&cutout, 20, 70);
    assert!(r < 50 && (40..80).contains(&g) && b > 165, "removed background reveals blue: {r}, {g}, {b}");
    let face = pixel_at(&cutout, 150, 70);
    assert!(face.iter().zip(pixel_at(&plain, 150, 70)).all(|(a, b)| a.abs_diff(b) < 15),
        "person stays visible: {face:?}");
    if video {
        let outside = render_rgb(&fixture, "outside-range.mp4", "0.5", "0.54");
        assert!(is_magenta(pixel_at(&outside, 20, 70)), "outside the source range the background stays visible");
    }
}

#[test]
fn tsx_clip_background_removal_uses_the_source_range() {
    background_removal_render(true);
}

#[test]
fn tsx_image_background_removal_reveals_the_underlay() {
    background_removal_render(false);
}

#[test]
fn tsx_matte_preview_matches_export_at_trimmed_and_reversed_source_times() {
    let fixture = Fixture::new();
    let source = r#"<timeline><track id="foreground">
        <clip id="person" src="person" start={0} end={0.375} in={0.125}
          playbackSpeed={2} DIRECTION muted
          backgroundRemoval={{enabled:true,sourceRange:{startTime:0.375,endTime:0.5}}} />
      </track><track id="underlay">
        <image id="under" src="alt" start={0} end={0.375} />
      </track></timeline>"#;
    let mut base = fixture.prepare(source);
    add_person(&fixture, &mut base, true);
    base.save(&fixture.0).unwrap();
    let preview_pixel = |px: &[u8]| -> [u8; 3] {
        px.as_chunks::<4>().0[70 * WIDTH as usize + 20][..3].try_into().unwrap()
    };
    for (direction, expected) in [("", [true, false, true, true]),
        ("playbackDirection=\"reverse\"", [true, true, false, true])] {
        source_apply(&fixture, &source.replace("DIRECTION", direction));
        let project = Project::load(&fixture.0).unwrap();
        let mut preview = Frames::new(Arc::new(project), &fixture.0, WIDTH, HEIGHT).unwrap();
        preview.use_preview_code_renderer(Path::new(ROOT), fixture.0.join("preview")).unwrap();
        for ((frame, (from, to)), magenta) in [(2, ("0.083", "0.124")), (3, ("0.125", "0.165")),
            (5, ("0.208", "0.249")), (7, ("0.291", "0.332"))].into_iter().zip(expected) {
            let exported = render_rgb(&fixture, &format!("frame-{frame}.mp4"), from, to);
            let expect = pixel_at(&exported, 20, 70);
            let actual = preview_pixel(preview.render(frame).unwrap());
            assert_eq!(is_magenta(expect), magenta, "export at {direction:?} frame {frame}: {expect:?}");
            assert!(actual.iter().zip(expect).all(|(a, b)| a.abs_diff(b) < 18),
                "preview at {direction:?} frame {frame}: {actual:?}, export {expect:?}");
        }
    }
}

#[test]
fn tsx_enabled_matte_reports_missing_or_failed_helper() {
    let fixture = Fixture::new();
    let source = r#"<timeline><track id="foreground">
        <image id="person" src="person" start={0} end={1} backgroundRemoval={{enabled:true}} />
      </track></timeline>"#;
    let mut base = fixture.prepare(source);
    add_person(&fixture, &mut base, false);
    base.save(&fixture.0).unwrap();
    source_apply(&fixture, source);
    let root = fixture.0.join("helpers");
    let matte = root.join("tools/matte");
    fs::create_dir_all(&matte).unwrap();
    for failure in ["matte.swift", "deliberate Vision failure"] {
        let project = Project::load(&fixture.0).unwrap();
        let mut preview = Frames::new(Arc::new(project), &fixture.0, WIDTH, HEIGHT).unwrap();
        let _ = preview.use_preview_code_renderer(&root, fixture.0.join("preview"));
        let Err(err) = preview.render(0) else {
            panic!("preview must not return an unmasked frame");
        };
        let message = format!("{err:#}");
        assert!(message.contains("background removal for person") && message.contains(failure), "{message}");
        let output = fixture.command().env("PLASTIC_HOME", &root)
            .args(["render", fixture.0.to_str().unwrap(), "--out", "failed.mp4", "--from", "0", "--to", "0.04", "--no-mattes"])
            .output().unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success() && stderr.contains("background removal for person") && stderr.contains(failure), "{stderr}");
        assert!(!fixture.0.join("failed.mp4").exists(), "the failed export must not publish a frame");
        fs::write(matte.join("matte.swift"),
            "import Foundation\nFileHandle.standardError.write(Data(\"deliberate Vision failure\".utf8))\nexit(1)\n").unwrap();
    }
}

#[test]
fn tsx_matte_cache_tracks_source_trim_and_settings_across_long_playback() {
    let fixture = Fixture::new();
    let make_video = |name, color| {
        fixture.ffmpeg(&["-f", "lavfi", "-i", &format!("color={color}:s=320x180:r=24:d=12"),
            "-c:v", "libx264", "-pix_fmt", "yuv420p", "-threads", "1", name]);
    };
    make_video("test.mov", "magenta");
    make_video("replacement.mov", "red");
    let source = r#"<timeline><track id="foreground">
        <clip id="video" src="video" start={0} end={22} in={TRIM} playbackSpeed={0.5016} muted
          backgroundRemoval={{enabled:true,sourceRange:{startTime:0,endTime:LIMIT}}} />
      </track><track id="underlay">
        <image id="under" src="alt" start={0} end={22} />
      </track></timeline>"#;
    let mut base = fixture.prepare(source);
    base.media.insert("video".into(), Media { name: "video".into(), path: "test.mov".into(),
        kind: MediaKind::Video { width: WIDTH, height: HEIGHT, duration: Time::from_millis(12000), has_audio: false } });
    base.save(&fixture.0).unwrap();
    let edit = |trim: &str, limit: &str| {
        source_apply(&fixture, &source.replace("TRIM", trim).replace("LIMIT", limit));
        Arc::new(Project::load(&fixture.0).unwrap())
    };

    // A fresh run alternates which half is transparent, so a stale mask changes the pixel.
    let root = fixture.0.join("helpers");
    let helper = root.join("tools/matte");
    fs::create_dir_all(&helper).unwrap();
    fs::write(helper.join("matte.swift"), r#"
import Foundation
let a = CommandLine.arguments
let from = Double(a[2])!, to = Double(a[3])!, w = Int(a[4])!, h = Int(a[5])!
let counter = URL(fileURLWithPath: a[1]).deletingLastPathComponent().appendingPathComponent("vision-runs")
let run = (Int((try? String(contentsOf: counter, encoding: .utf8)) ?? "") ?? 0) + 1
try String(run).write(to: counter, atomically: true, encoding: .utf8)
let count = Int(((to - from) * 24).rounded())
for i in 0..<count {
    let left: UInt8 = (run + i) % 2 == 0 ? 255 : 0
    let row = [UInt8](repeating: left, count: w / 2) + [UInt8](repeating: 255 - left, count: w / 2)
    for _ in 0..<h { FileHandle.standardOutput.write(Data(row)) }
}
FileHandle.standardError.write(Data("first \(from) frames \(count)\n".utf8))
"#).unwrap();
    let mut preview = Frames::new(edit("0", "12"), &fixture.0, WIDTH, HEIGHT).unwrap();
    let _ = preview.use_preview_code_renderer(&root, fixture.0.join("preview"));
    let pixel = |preview: &mut Frames, frame| -> [u8; 3] {
        preview.render(frame).unwrap().as_chunks::<4>().0[70 * WIDTH as usize + 20][..3].try_into().unwrap()
    };
    let is_blue = |[r, g, b]: [u8; 3]| r < 50 && (40..80).contains(&g) && b > 165;

    let output = fixture.command().env("PLASTIC_HOME", &root)
        .args(["render", fixture.0.to_str().unwrap(), "--out", "nearest.mp4", "--from", "0", "--to", "0.082", "--no-mattes"])
        .output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let output = Command::new("ffmpeg").current_dir(&fixture.0)
        .args(["-nostdin", "-v", "error", "-i", "nearest.mp4", "-pix_fmt", "rgb24", "-f", "rawvideo", "pipe:1"])
        .output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let frame_bytes = (WIDTH * HEIGHT * 3) as usize;
    assert_eq!(output.stdout.len(), 2 * frame_bytes);
    assert!(is_blue(pixel_at(&output.stdout, 20, 70)));
    assert!(is_magenta(pixel_at(&output.stdout[frame_bytes..], 20, 70)),
        "export must display source frame 1's mask before Matroska's rounded midpoint");
    fs::remove_file(fixture.0.join("vision-runs")).unwrap();

    assert!(is_blue(pixel(&mut preview, 0)));
    assert!(is_magenta(pixel(&mut preview, 1)), "source frame 1 is nearer before rounding the matte PTS to milliseconds");
    assert!(is_blue(pixel(&mut preview, 474)));
    assert!(is_magenta(pixel(&mut preview, 479)));
    assert!(is_blue(pixel(&mut preview, 481)));
    assert!(is_blue(pixel(&mut preview, 0)));
    let runs = || fs::read_to_string(fixture.0.join("vision-runs")).unwrap();
    assert_eq!(runs(), "2", "one inference per source window, including repeat seeks");

    preview.set_project(edit("0.5", "12"));
    assert!(is_blue(pixel(&mut preview, 0)), "trim must use the new mask");
    assert_eq!(runs(), "3");
    preview.set_project(edit("0.5", "11.75"));
    assert!(is_magenta(pixel(&mut preview, 0)), "settings change must use the new mask");
    assert_eq!(runs(), "4");
    fs::rename(fixture.0.join("replacement.mov"), fixture.0.join("test.mov")).unwrap();
    assert!(is_blue(pixel(&mut preview, 0)), "file replacement must use the new mask");
    let [r, g, b] = pixel(&mut preview, 1);
    assert!(r > 200 && g < 60 && b < 60, "the newly visible source is red: {r}, {g}, {b}");
    assert_eq!(runs(), "5");
}

#[test]
fn tsx_subject_occlusion_keeps_background_and_occludes_caption() {
    let fixture = Fixture::new();
    let source = r##"<timeline>
      <track id="captions" kind="caption">
        <caption id="title" start={0} end={0.75} captionPresetId="classic" captionPosition="center"
          captionText="MMMMM" captionFontSize={260} captionTextColor="#ffffff" captionComposition={{mode:"behind-subject",fallback:"front"}} />
      </track>
      <track id="footage"><clip id="person" src="person" start={0} end={0.75} muted MATTE /></track>
    </timeline>"##;
    let mut base = fixture.prepare(source);
    add_person(&fixture, &mut base, true);
    base.save(&fixture.0).unwrap();
    let render = |name, flag| {
        source_apply(&fixture, &source.replace("MATTE", flag));
        render_rgb(&fixture, name, "0.25", "0.29")
    };
    let front = render("front.mp4", "subjectOcclusion={{enabled:false}}");
    let behind = render("behind.mp4", "subjectOcclusion={{enabled:true,status:\"ready\"}}");
    let printed = source_print(&fixture);
    let tree = tsx::parse(&printed).unwrap();
    assert_eq!(tree.root.children[1].children[0].props["subjectOcclusion"],
        serde_json::json!({"enabled":true,"status":"ready"}));
    replay(&fixture, &base, &printed);
    assert_eq!(render_rgb(&fixture, "replay-behind.mp4", "0.25", "0.29"), behind);
    let outside = pixel_at(&front, 20, 130);
    assert!(is_magenta(outside), "opaque reference background: {outside:?}");
    assert!(pixel_at(&behind, 20, 130).iter().zip(outside).all(|(a, b)| a.abs_diff(b) < 12),
        "subject occlusion retains the original clip background");
    let (front_white, behind_white) = (white_pixel_count(&front), white_pixel_count(&behind));
    assert!(behind_white > 200 && front_white > behind_white + 400,
        "the person occludes only part of the title: front={front_white}, behind={behind_white}");
    let project = Project::load(&fixture.0).unwrap();
    let mut preview = Frames::new(Arc::new(project), &fixture.0, WIDTH, HEIGHT).unwrap();
    let rgb: Vec<_> = preview.render(6).unwrap().as_chunks::<4>().0.iter().flat_map(|p| p[..3].iter().copied()).collect();
    assert!(white_pixel_count(&rgb).abs_diff(behind_white) < 100, "preview shows the same partially occluded title");
}

#[test]
fn tsx_subject_occlusion_reveals_hidden_code_once_ready() {
    use plastic_render::export::CodeFrameWorker;
    let fixture = Fixture::new();
    let source = r##"<timeline>
      <track id="graphics">
        <code id="graphic" start={0} end={0.75} captionComposition={{mode:"behind-subject",fallback:"hide"}}
          codeComposition={{width:320,height:180,source:"export default ({width,height}) => <div style={{width,height,background:'#00ff00'}} />"}} />
      </track>
      <track id="footage"><clip id="person" src="person" start={0} end={0.75} muted
        subjectOcclusion={{enabled:true,sourceRange:{startTime:0.25,endTime:0.5}}} /></track>
    </timeline>"##;
    let mut base = fixture.prepare(source);
    add_person(&fixture, &mut base, true);
    base.save(&fixture.0).unwrap();
    source_apply(&fixture, source);
    let project = Project::load(&fixture.0).unwrap();
    let mut preview = Frames::new(Arc::new(project), &fixture.0, WIDTH, HEIGHT).unwrap();
    let root = Path::new(ROOT);
    preview.use_preview_code_renderer(root, fixture.0.join("preview")).unwrap();
    for (frame, (from, to), visible) in [(2, ("0.083", "0.124"), false), (6, ("0.25", "0.29"), true)] {
        for job in preview.missing_code_jobs(frame).unwrap() {
            CodeFrameWorker::default().render_preview(&job, root, &Default::default()).unwrap();
        }
        let exported = render_rgb(&fixture, &format!("code-{frame}.mp4"), from, to);
        let rgba = preview.render(frame).unwrap().as_chunks::<4>().0;
        let sample = |x: usize| -> [u8; 3] { rgba[70 * WIDTH as usize + x][..3].try_into().unwrap() };
        let green = |[r, g, b]: [u8; 3]| g > 200 && r < 60 && b < 60;
        assert_eq!(green(sample(20)), visible);
        assert_eq!(green(pixel_at(&exported, 20, 70)), visible);
        assert!(!green(sample(150)) && !green(pixel_at(&exported, 150, 70)), "the person must occlude the graphic");
    }
}

macro_rules! cases {
    ($($test:ident => $id:literal,)*) => {
        $(#[test] fn $test() { witness($id); })*
    };
}

cases! {
    tsx_caption_transform_flipx => "tsx.caption.transform.flipX",
    tsx_caption_crop => "tsx.caption.crop",
    tsx_caption_crop_bottom => "tsx.caption.crop.bottom",
    tsx_caption_crop_left => "tsx.caption.crop.left",
    tsx_caption_crop_right => "tsx.caption.crop.right",
    tsx_caption_crop_top => "tsx.caption.crop.top",
    tsx_adjustment_zindex => "tsx.adjustment.zIndex",
    tsx_caption_blendmode => "tsx.caption.blendMode",
    tsx_caption_zindex => "tsx.caption.zIndex",
    tsx_code_borderradius => "tsx.code.borderRadius",
    tsx_shader_zindex => "tsx.shader.zIndex",
    tsx_caption_captioncomposition_fallback => "tsx.caption.captionComposition.fallback",
    tsx_adjustment_colorgrade_lut_file => "tsx.adjustment.colorGrade.lut.file",
    tsx_adjustment_colorgrade_match_at => "tsx.adjustment.colorGrade.match.at",
    tsx_adjustment_colorgrade_match_reference => "tsx.adjustment.colorGrade.match.reference",
    tsx_adjustment_colorgrade_match_strength => "tsx.adjustment.colorGrade.match.strength",
    tsx_clip_colorgrade_lut_file => "tsx.clip.colorGrade.lut.file",
    tsx_clip_colorgrade_match_at => "tsx.clip.colorGrade.match.at",
    tsx_clip_colorgrade_match_frame => "tsx.clip.colorGrade.match.frame",
    tsx_clip_colorgrade_match_strength => "tsx.clip.colorGrade.match.strength",
    tsx_image_colorgrade_lut_file => "tsx.image.colorGrade.lut.file",
    tsx_image_colorgrade_match => "tsx.image.colorGrade.match",
    tsx_image_colorgrade_match_at => "tsx.image.colorGrade.match.at",
    tsx_image_colorgrade_match_frame => "tsx.image.colorGrade.match.frame",
    tsx_image_colorgrade_match_reference => "tsx.image.colorGrade.match.reference",
    tsx_image_colorgrade_match_strength => "tsx.image.colorGrade.match.strength",
    tsx_adjustment_colorgrade_wheels_gain_y => "tsx.adjustment.colorGrade.wheels.gain.y",
    tsx_adjustment_colorgrade_wheels_gamma_y => "tsx.adjustment.colorGrade.wheels.gamma.y",
    tsx_adjustment_colorgrade_wheels_lift_y => "tsx.adjustment.colorGrade.wheels.lift.y",
    tsx_adjustment_colorgrade_wheels_offset_y => "tsx.adjustment.colorGrade.wheels.offset.y",
    tsx_clip_colorgrade_wheels_gain_y => "tsx.clip.colorGrade.wheels.gain.y",
    tsx_clip_colorgrade_wheels_gamma_y => "tsx.clip.colorGrade.wheels.gamma.y",
    tsx_clip_colorgrade_wheels_lift_y => "tsx.clip.colorGrade.wheels.lift.y",
    tsx_clip_colorgrade_wheels_offset_y => "tsx.clip.colorGrade.wheels.offset.y",
    tsx_image_colorgrade_wheels_gain_y => "tsx.image.colorGrade.wheels.gain.y",
    tsx_image_colorgrade_wheels_gamma_y => "tsx.image.colorGrade.wheels.gamma.y",
    tsx_image_colorgrade_wheels_lift_y => "tsx.image.colorGrade.wheels.lift.y",
    tsx_image_colorgrade_wheels_offset_y => "tsx.image.colorGrade.wheels.offset.y",
    tsx_adjustment => "tsx.adjustment",
    tsx_adjustment_adjustmentkind => "tsx.adjustment.adjustmentKind",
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
    tsx_adjustment_colorgrade_lut_intensity => "tsx.adjustment.colorGrade.lut.intensity",
    tsx_adjustment_colorgrade_lut_preset => "tsx.adjustment.colorGrade.lut.preset",
    tsx_adjustment_colorgrade_lut_stage => "tsx.adjustment.colorGrade.lut.stage",
    tsx_adjustment_colorgrade_saturation => "tsx.adjustment.colorGrade.saturation",
    tsx_adjustment_colorgrade_wheels => "tsx.adjustment.colorGrade.wheels",
    tsx_adjustment_colorgrade_wheels_gain => "tsx.adjustment.colorGrade.wheels.gain",
    tsx_adjustment_colorgrade_wheels_gain_b => "tsx.adjustment.colorGrade.wheels.gain.b",
    tsx_adjustment_colorgrade_wheels_gain_g => "tsx.adjustment.colorGrade.wheels.gain.g",
    tsx_adjustment_colorgrade_wheels_gain_r => "tsx.adjustment.colorGrade.wheels.gain.r",
    tsx_adjustment_colorgrade_wheels_gamma => "tsx.adjustment.colorGrade.wheels.gamma",
    tsx_adjustment_colorgrade_wheels_gamma_b => "tsx.adjustment.colorGrade.wheels.gamma.b",
    tsx_adjustment_colorgrade_wheels_gamma_g => "tsx.adjustment.colorGrade.wheels.gamma.g",
    tsx_adjustment_colorgrade_wheels_gamma_r => "tsx.adjustment.colorGrade.wheels.gamma.r",
    tsx_adjustment_colorgrade_wheels_lift => "tsx.adjustment.colorGrade.wheels.lift",
    tsx_adjustment_colorgrade_wheels_lift_b => "tsx.adjustment.colorGrade.wheels.lift.b",
    tsx_adjustment_colorgrade_wheels_lift_g => "tsx.adjustment.colorGrade.wheels.lift.g",
    tsx_adjustment_colorgrade_wheels_lift_r => "tsx.adjustment.colorGrade.wheels.lift.r",
    tsx_adjustment_colorgrade_wheels_offset => "tsx.adjustment.colorGrade.wheels.offset",
    tsx_adjustment_colorgrade_wheels_offset_b => "tsx.adjustment.colorGrade.wheels.offset.b",
    tsx_adjustment_colorgrade_wheels_offset_g => "tsx.adjustment.colorGrade.wheels.offset.g",
    tsx_adjustment_colorgrade_wheels_offset_r => "tsx.adjustment.colorGrade.wheels.offset.r",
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
    tsx_adjustment_effects => "tsx.adjustment.effects",
    tsx_adjustment_effects_type => "tsx.adjustment.effects.type",
    tsx_adjustment_effects_unknownattributes => "tsx.adjustment.effects.unknownAttributes",
    tsx_adjustment_end => "tsx.adjustment.end",
    tsx_adjustment_hidden => "tsx.adjustment.hidden",
    tsx_adjustment_layoutpresetid => "tsx.adjustment.layoutPresetId",
    tsx_adjustment_layoutslots => "tsx.adjustment.layoutSlots",
    tsx_adjustment_lutintensity => "tsx.adjustment.lutIntensity",
    tsx_adjustment_lutpresetid => "tsx.adjustment.lutPresetId",
    tsx_adjustment_pending => "tsx.adjustment.pending",
    tsx_adjustment_start => "tsx.adjustment.start",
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
    tsx_audio_end => "tsx.audio.end",
    tsx_audio_hidden => "tsx.audio.hidden",
    tsx_audio_in => "tsx.audio.in",
    tsx_audio_pending => "tsx.audio.pending",
    tsx_audio_playbackdirection => "tsx.audio.playbackDirection",
    tsx_audio_playbackspeed => "tsx.audio.playbackSpeed",
    tsx_audio_src => "tsx.audio.src",
    tsx_audio_start => "tsx.audio.start",
    tsx_audio_volume => "tsx.audio.volume",
    tsx_caption => "tsx.caption",
    tsx_caption_captionfontfamily => "tsx.caption.captionFontFamily",
    tsx_caption_captionfontsize => "tsx.caption.captionFontSize",
    tsx_caption_captionhighlightcolor => "tsx.caption.captionHighlightColor",
    tsx_caption_captionposition => "tsx.caption.captionPosition",
    tsx_caption_captionpresetid => "tsx.caption.captionPresetId",
    tsx_caption_captionsegments => "tsx.caption.captionSegments",
    tsx_caption_captionsegments_endtime => "tsx.caption.captionSegments.endTime",
    tsx_caption_captionsegments_starttime => "tsx.caption.captionSegments.startTime",
    tsx_caption_captionsegments_text => "tsx.caption.captionSegments.text",
    tsx_caption_captionsegments_wordtimings => "tsx.caption.captionSegments.wordTimings",
    tsx_caption_captionsegments_wordtimings_end => "tsx.caption.captionSegments.wordTimings.end",
    tsx_caption_captionsegments_wordtimings_start => "tsx.caption.captionSegments.wordTimings.start",
    tsx_caption_captionsegments_wordtimings_word => "tsx.caption.captionSegments.wordTimings.word",
    tsx_caption_captiontext => "tsx.caption.captionText",
    tsx_caption_captiontextcolor => "tsx.caption.captionTextColor",
    tsx_caption_captionwordtimings => "tsx.caption.captionWordTimings",
    tsx_caption_end => "tsx.caption.end",
    tsx_caption_hidden => "tsx.caption.hidden",
    tsx_caption_opacity => "tsx.caption.opacity",
    tsx_caption_pending => "tsx.caption.pending",
    tsx_caption_start => "tsx.caption.start",
    tsx_caption_transform => "tsx.caption.transform",
    tsx_caption_transform_rotation => "tsx.caption.transform.rotation",
    tsx_caption_transform_scale => "tsx.caption.transform.scale",
    tsx_caption_transform_x => "tsx.caption.transform.x",
    tsx_caption_transform_y => "tsx.caption.transform.y",
    tsx_clip => "tsx.clip",
    tsx_clip_audiofadein => "tsx.clip.audioFadeIn",
    tsx_clip_audiofadein_duration => "tsx.clip.audioFadeIn.duration",
    tsx_clip_audiofadein_easing => "tsx.clip.audioFadeIn.easing",
    tsx_clip_audiofadeout => "tsx.clip.audioFadeOut",
    tsx_clip_audiofadeout_duration => "tsx.clip.audioFadeOut.duration",
    tsx_clip_audiofadeout_easing => "tsx.clip.audioFadeOut.easing",
    tsx_clip_autoreframe => "tsx.clip.autoReframe",
    tsx_clip_blendmode => "tsx.clip.blendMode",
    tsx_clip_borderradius => "tsx.clip.borderRadius",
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
    tsx_clip_colorgrade_lut_intensity => "tsx.clip.colorGrade.lut.intensity",
    tsx_clip_colorgrade_lut_preset => "tsx.clip.colorGrade.lut.preset",
    tsx_clip_colorgrade_lut_stage => "tsx.clip.colorGrade.lut.stage",
    tsx_clip_colorgrade_saturation => "tsx.clip.colorGrade.saturation",
    tsx_clip_colorgrade_wheels => "tsx.clip.colorGrade.wheels",
    tsx_clip_colorgrade_wheels_gain => "tsx.clip.colorGrade.wheels.gain",
    tsx_clip_colorgrade_wheels_gain_b => "tsx.clip.colorGrade.wheels.gain.b",
    tsx_clip_colorgrade_wheels_gain_g => "tsx.clip.colorGrade.wheels.gain.g",
    tsx_clip_colorgrade_wheels_gain_r => "tsx.clip.colorGrade.wheels.gain.r",
    tsx_clip_colorgrade_wheels_gamma => "tsx.clip.colorGrade.wheels.gamma",
    tsx_clip_colorgrade_wheels_gamma_b => "tsx.clip.colorGrade.wheels.gamma.b",
    tsx_clip_colorgrade_wheels_gamma_g => "tsx.clip.colorGrade.wheels.gamma.g",
    tsx_clip_colorgrade_wheels_gamma_r => "tsx.clip.colorGrade.wheels.gamma.r",
    tsx_clip_colorgrade_wheels_lift => "tsx.clip.colorGrade.wheels.lift",
    tsx_clip_colorgrade_wheels_lift_b => "tsx.clip.colorGrade.wheels.lift.b",
    tsx_clip_colorgrade_wheels_lift_g => "tsx.clip.colorGrade.wheels.lift.g",
    tsx_clip_colorgrade_wheels_lift_r => "tsx.clip.colorGrade.wheels.lift.r",
    tsx_clip_colorgrade_wheels_offset => "tsx.clip.colorGrade.wheels.offset",
    tsx_clip_colorgrade_wheels_offset_b => "tsx.clip.colorGrade.wheels.offset.b",
    tsx_clip_colorgrade_wheels_offset_g => "tsx.clip.colorGrade.wheels.offset.g",
    tsx_clip_colorgrade_wheels_offset_r => "tsx.clip.colorGrade.wheels.offset.r",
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
    tsx_clip_end => "tsx.clip.end",
    tsx_clip_gaussianblur => "tsx.clip.gaussianBlur",
    tsx_clip_hidden => "tsx.clip.hidden",
    tsx_clip_in => "tsx.clip.in",
    tsx_clip_keyframetracks => "tsx.clip.keyframeTracks",
    tsx_clip_keyframetracks_easing => "tsx.clip.keyframeTracks.easing",
    tsx_clip_keyframetracks_keyframes => "tsx.clip.keyframeTracks.keyframes",
    tsx_clip_keyframetracks_keyframes_time => "tsx.clip.keyframeTracks.keyframes.time",
    tsx_clip_keyframetracks_keyframes_value => "tsx.clip.keyframeTracks.keyframes.value",
    tsx_clip_keyframetracks_property => "tsx.clip.keyframeTracks.property",
    tsx_clip_muted => "tsx.clip.muted",
    tsx_clip_opacity => "tsx.clip.opacity",
    tsx_clip_out => "tsx.clip.out",
    tsx_clip_pending => "tsx.clip.pending",
    tsx_clip_playbackdirection => "tsx.clip.playbackDirection",
    tsx_clip_playbackspeed => "tsx.clip.playbackSpeed",
    tsx_clip_src => "tsx.clip.src",
    tsx_clip_start => "tsx.clip.start",
    tsx_clip_transform => "tsx.clip.transform",
    tsx_clip_transform_flipx => "tsx.clip.transform.flipX",
    tsx_clip_transform_rotation => "tsx.clip.transform.rotation",
    tsx_clip_transform_scale => "tsx.clip.transform.scale",
    tsx_clip_transform_x => "tsx.clip.transform.x",
    tsx_clip_transform_y => "tsx.clip.transform.y",
    tsx_clip_transitionin => "tsx.clip.transitionIn",
    tsx_clip_transitionin_duration => "tsx.clip.transitionIn.duration",
    tsx_clip_transitionout => "tsx.clip.transitionOut",
    tsx_clip_transitionout_duration => "tsx.clip.transitionOut.duration",
    tsx_clip_volume => "tsx.clip.volume",
    tsx_clip_zindex => "tsx.clip.zIndex",
    tsx_code => "tsx.code",
    tsx_code_blendmode => "tsx.code.blendMode",
    tsx_code_codecomposition => "tsx.code.codeComposition",
    tsx_code_codecomposition_assets => "tsx.code.codeComposition.assets",
    tsx_code_codecomposition_assets_in => "tsx.code.codeComposition.assets.in",
    tsx_code_codecomposition_assets_loop => "tsx.code.codeComposition.assets.loop",
    tsx_code_codecomposition_assets_src => "tsx.code.codeComposition.assets.src",
    tsx_code_codecomposition_height => "tsx.code.codeComposition.height",
    tsx_code_codecomposition_source => "tsx.code.codeComposition.source",
    tsx_code_codecomposition_width => "tsx.code.codeComposition.width",
    tsx_code_crop => "tsx.code.crop",
    tsx_code_crop_bottom => "tsx.code.crop.bottom",
    tsx_code_crop_left => "tsx.code.crop.left",
    tsx_code_crop_right => "tsx.code.crop.right",
    tsx_code_crop_top => "tsx.code.crop.top",
    tsx_code_end => "tsx.code.end",
    tsx_code_hidden => "tsx.code.hidden",
    tsx_code_in => "tsx.code.in",
    tsx_code_keyframetracks => "tsx.code.keyframeTracks",
    tsx_code_keyframetracks_easing => "tsx.code.keyframeTracks.easing",
    tsx_code_keyframetracks_keyframes => "tsx.code.keyframeTracks.keyframes",
    tsx_code_keyframetracks_keyframes_time => "tsx.code.keyframeTracks.keyframes.time",
    tsx_code_keyframetracks_keyframes_value => "tsx.code.keyframeTracks.keyframes.value",
    tsx_code_keyframetracks_property => "tsx.code.keyframeTracks.property",
    tsx_code_opacity => "tsx.code.opacity",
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
    tsx_code_transitionout => "tsx.code.transitionOut",
    tsx_code_transitionout_duration => "tsx.code.transitionOut.duration",
    tsx_code_zindex => "tsx.code.zIndex",
    tsx_image => "tsx.image",
    tsx_image_autoreframe => "tsx.image.autoReframe",
    tsx_image_blendmode => "tsx.image.blendMode",
    tsx_image_borderradius => "tsx.image.borderRadius",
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
    tsx_image_colorgrade_lut_intensity => "tsx.image.colorGrade.lut.intensity",
    tsx_image_colorgrade_lut_preset => "tsx.image.colorGrade.lut.preset",
    tsx_image_colorgrade_lut_stage => "tsx.image.colorGrade.lut.stage",
    tsx_image_colorgrade_saturation => "tsx.image.colorGrade.saturation",
    tsx_image_colorgrade_wheels => "tsx.image.colorGrade.wheels",
    tsx_image_colorgrade_wheels_gain => "tsx.image.colorGrade.wheels.gain",
    tsx_image_colorgrade_wheels_gain_b => "tsx.image.colorGrade.wheels.gain.b",
    tsx_image_colorgrade_wheels_gain_g => "tsx.image.colorGrade.wheels.gain.g",
    tsx_image_colorgrade_wheels_gain_r => "tsx.image.colorGrade.wheels.gain.r",
    tsx_image_colorgrade_wheels_gamma => "tsx.image.colorGrade.wheels.gamma",
    tsx_image_colorgrade_wheels_gamma_b => "tsx.image.colorGrade.wheels.gamma.b",
    tsx_image_colorgrade_wheels_gamma_g => "tsx.image.colorGrade.wheels.gamma.g",
    tsx_image_colorgrade_wheels_gamma_r => "tsx.image.colorGrade.wheels.gamma.r",
    tsx_image_colorgrade_wheels_lift => "tsx.image.colorGrade.wheels.lift",
    tsx_image_colorgrade_wheels_lift_b => "tsx.image.colorGrade.wheels.lift.b",
    tsx_image_colorgrade_wheels_lift_g => "tsx.image.colorGrade.wheels.lift.g",
    tsx_image_colorgrade_wheels_lift_r => "tsx.image.colorGrade.wheels.lift.r",
    tsx_image_colorgrade_wheels_offset => "tsx.image.colorGrade.wheels.offset",
    tsx_image_colorgrade_wheels_offset_b => "tsx.image.colorGrade.wheels.offset.b",
    tsx_image_colorgrade_wheels_offset_g => "tsx.image.colorGrade.wheels.offset.g",
    tsx_image_colorgrade_wheels_offset_r => "tsx.image.colorGrade.wheels.offset.r",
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
    tsx_image_end => "tsx.image.end",
    tsx_image_gaussianblur => "tsx.image.gaussianBlur",
    tsx_image_hidden => "tsx.image.hidden",
    tsx_image_keyframetracks => "tsx.image.keyframeTracks",
    tsx_image_keyframetracks_easing => "tsx.image.keyframeTracks.easing",
    tsx_image_keyframetracks_keyframes => "tsx.image.keyframeTracks.keyframes",
    tsx_image_keyframetracks_keyframes_time => "tsx.image.keyframeTracks.keyframes.time",
    tsx_image_keyframetracks_keyframes_value => "tsx.image.keyframeTracks.keyframes.value",
    tsx_image_keyframetracks_property => "tsx.image.keyframeTracks.property",
    tsx_image_opacity => "tsx.image.opacity",
    tsx_image_pending => "tsx.image.pending",
    tsx_image_src => "tsx.image.src",
    tsx_image_start => "tsx.image.start",
    tsx_image_transform => "tsx.image.transform",
    tsx_image_transform_flipx => "tsx.image.transform.flipX",
    tsx_image_transform_rotation => "tsx.image.transform.rotation",
    tsx_image_transform_scale => "tsx.image.transform.scale",
    tsx_image_transform_x => "tsx.image.transform.x",
    tsx_image_transform_y => "tsx.image.transform.y",
    tsx_image_transitionin => "tsx.image.transitionIn",
    tsx_image_transitionin_duration => "tsx.image.transitionIn.duration",
    tsx_image_transitionout => "tsx.image.transitionOut",
    tsx_image_transitionout_duration => "tsx.image.transitionOut.duration",
    tsx_image_zindex => "tsx.image.zIndex",
    tsx_shader => "tsx.shader",
    tsx_shader_end => "tsx.shader.end",
    tsx_shader_hidden => "tsx.shader.hidden",
    tsx_shader_shadercomposition => "tsx.shader.shaderComposition",
    tsx_shader_shadercomposition_amount => "tsx.shader.shaderComposition.amount",
    tsx_shader_shadercomposition_fadein => "tsx.shader.shaderComposition.fadeIn",
    tsx_shader_shadercomposition_fadeout => "tsx.shader.shaderComposition.fadeOut",
    tsx_shader_shadercomposition_params => "tsx.shader.shaderComposition.params",
    tsx_shader_shadercomposition_region => "tsx.shader.shaderComposition.region",
    tsx_shader_shadercomposition_source => "tsx.shader.shaderComposition.source",
    tsx_shader_start => "tsx.shader.start",
    tsx_text => "tsx.text",
    tsx_text_backgroundcolor => "tsx.text.backgroundColor",
    tsx_text_backgroundopacity => "tsx.text.backgroundOpacity",
    tsx_text_backgroundpadding => "tsx.text.backgroundPadding",
    tsx_text_blendmode => "tsx.text.blendMode",
    tsx_text_borderradius => "tsx.text.borderRadius",
    tsx_text_color => "tsx.text.color",
    tsx_text_crop => "tsx.text.crop",
    tsx_text_crop_bottom => "tsx.text.crop.bottom",
    tsx_text_crop_left => "tsx.text.crop.left",
    tsx_text_crop_right => "tsx.text.crop.right",
    tsx_text_crop_top => "tsx.text.crop.top",
    tsx_text_end => "tsx.text.end",
    tsx_text_fontfamily => "tsx.text.fontFamily",
    tsx_text_fontsize => "tsx.text.fontSize",
    tsx_text_fontstyle => "tsx.text.fontStyle",
    tsx_text_fontweight => "tsx.text.fontWeight",
    tsx_text_hidden => "tsx.text.hidden",
    tsx_text_keyframetracks => "tsx.text.keyframeTracks",
    tsx_text_keyframetracks_easing => "tsx.text.keyframeTracks.easing",
    tsx_text_keyframetracks_keyframes => "tsx.text.keyframeTracks.keyframes",
    tsx_text_keyframetracks_keyframes_time => "tsx.text.keyframeTracks.keyframes.time",
    tsx_text_keyframetracks_keyframes_value => "tsx.text.keyframeTracks.keyframes.value",
    tsx_text_keyframetracks_property => "tsx.text.keyframeTracks.property",
    tsx_text_letterspacing => "tsx.text.letterSpacing",
    tsx_text_lineheight => "tsx.text.lineHeight",
    tsx_text_opacity => "tsx.text.opacity",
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
    tsx_text_textcontent => "tsx.text.textContent",
    tsx_text_transform => "tsx.text.transform",
    tsx_text_transform_flipx => "tsx.text.transform.flipX",
    tsx_text_transform_rotation => "tsx.text.transform.rotation",
    tsx_text_transform_scale => "tsx.text.transform.scale",
    tsx_text_transform_x => "tsx.text.transform.x",
    tsx_text_transform_y => "tsx.text.transform.y",
    tsx_text_transitionin => "tsx.text.transitionIn",
    tsx_text_transitionin_duration => "tsx.text.transitionIn.duration",
    tsx_text_transitionout => "tsx.text.transitionOut",
    tsx_text_transitionout_duration => "tsx.text.transitionOut.duration",
    tsx_text_zindex => "tsx.text.zIndex",
    tsx_track_kind_layout => "tsx.track.kind.layout",
    tsx_track_muted => "tsx.track.muted",
    tsx_track_visible => "tsx.track.visible",
}

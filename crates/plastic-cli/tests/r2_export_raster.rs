use plastic_core::model::{Canvas, Content, Item, Media, MediaKind, Project, Track, TrackKind};
use plastic_core::time::Time;
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::time::{SystemTime, UNIX_EPOCH};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        // Tests run in parallel threads; the counter keeps same-nanosecond fixtures apart.
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "plastic-r2-raster-{}-{n}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        let fixture = Self(dir);
        for folder in ["home", "library", "cut.plastic"] {
            fs::create_dir(fixture.0.join(folder)).unwrap();
        }
        let (w, h) = (96, 64);
        let frames = [
            ("red", [220, 0, 0].repeat(w * h)),
            ("black", vec![0; w * h * 3]),
            (
                "gradient",
                (0..h)
                    .flat_map(|y| {
                        (0..w).flat_map(move |x| {
                            [
                                (x * 255 / (w - 1)) as u8,
                                (y * 255 / (h - 1)) as u8,
                                ((5 * x + 2 * y) % 256) as u8,
                            ]
                        })
                    })
                    .collect(),
            ),
        ];
        for (name, pixels) in frames {
            let path = fixture.0.join(format!("cut.plastic/{name}.png"));
            let mut encoder =
                png::Encoder::new(fs::File::create(path).unwrap(), w as u32, h as u32);
            encoder.set_color(png::ColorType::Rgb);
            encoder.set_depth(png::BitDepth::Eight);
            encoder
                .write_header()
                .unwrap()
                .write_image_data(&pixels)
                .unwrap();
        }
        fixture
    }

    fn save(&self, clips: &[(&str, f64, f64)]) {
        let p = Project {
            id: "cut".into(),
            name: "Export test".into(),
            canvas: Canvas {
                width: 1920,
                height: 1080,
                fps: 24,
                sample_rate: 48000,
            },
            media: clips
                .iter()
                .map(|&(name, _, _)| {
                    (
                        name.into(),
                        Media {
                            name: name.into(),
                            path: PathBuf::from(format!("{name}.png")),
                            kind: MediaKind::Image {
                                width: 96,
                                height: 64,
                            },
                        },
                    )
                })
                .collect(),
            tracks: vec![Track {
                id: "video".into(),
                name: "Video".into(),
                kind: TrackKind::Video,
                visible: true,
                muted: false,
                locked: false,
                solo: false,
                unsupported: Default::default(),
                items: clips
                    .iter()
                    .enumerate()
                    .map(|(i, &(name, start, end))| Item {
                        id: format!("clip-{i}"),
                        name: name.into(),
                        start: Time::from_secs_ms(start),
                        end: Time::from_secs_ms(end),
                        hidden: false,
                        z_index: 0.0,
                        unsupported: Default::default(),
                        content: Content::Image {
                            media: name.into(),
                            look: Default::default(),
                        },
                    })
                    .collect(),
            }],
            markers: Vec::new(),
            provenance: None,
        };
        p.save(&self.0.join("cut.plastic")).unwrap();
    }

    fn command(&self, bin: &str) -> Command {
        let mut cmd = Command::new(bin);
        cmd.current_dir(&self.0)
            .env("HOME", self.0.join("home"))
            .env("PLASTIC_LIBRARY", self.0.join("library"))
            .env("TMPDIR", &self.0);
        cmd
    }

    fn export(&self, file: &str, args: &[&str]) -> Value {
        let output = checked(
            self.command(env!("CARGO_BIN_EXE_plastic"))
                .args(["export", "cut.plastic", file])
                .args(args)
                .arg("--json"),
        );
        serde_json::from_slice(&output.stdout).unwrap()
    }

    fn probe(&self, file: &str, args: &[&str]) -> Value {
        let output = checked(
            self.command("ffprobe")
                .args(["-v", "error", "-of", "json"])
                .args(args)
                .arg(file),
        );
        serde_json::from_slice(&output.stdout).unwrap()
    }

    fn decode(&self, file: &str, select: Option<&str>) -> Vec<u8> {
        let mut cmd = self.command("ffmpeg");
        cmd.args([
            "-nostdin",
            "-v",
            "error",
            "-i",
            file,
            "-an",
            "-fps_mode",
            "passthrough",
        ]);
        if let Some(filter) = select {
            cmd.args(["-vf", filter]);
        }
        checked(cmd.args(["-f", "rawvideo", "-pix_fmt", "rgb24", "pipe:1"])).stdout
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn checked(cmd: &mut Command) -> Output {
    let result = cmd.output().unwrap();
    assert!(
        result.status.success(),
        "{cmd:?}: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    result
}

#[test]
fn r2_export_gif_decodes_exact_range_and_palette() {
    let f = Fixture::new();
    f.save(&[("red", 0.04, 0.06), ("gradient", 0.06, 0.8)]);
    let opts = [
        "--size", "96x64", "--from", "0.053", "--to", "0.481", "--fps", "15",
    ];
    for (file, colors, dither) in [
        ("none.gif", "64", "none"),
        ("floyd.gif", "64", "floyd-steinberg"),
        ("atkinson.gif", "64", "atkinson"),
        ("large.gif", "128", "none"),
    ] {
        let mut args = opts.to_vec();
        args.extend(["--colors", colors, "--dither", dither]);
        assert_eq!(f.export(file, &args)["stats"]["frames"], 7);
    }
    let file = "none.gif";
    let probe = f.probe(file, &["-show_streams", "-show_packets"]);
    let streams = probe["streams"].as_array().unwrap();
    assert_eq!(streams.len(), 1, "GIF has no audio");
    assert_eq!(streams[0]["codec_name"], "gif");
    let packets = probe["packets"].as_array().unwrap();
    assert_eq!(packets.len(), 7);
    for (i, packet) in packets.iter().enumerate() {
        let pts = packet["pts_time"].as_str().unwrap().parse::<f64>().unwrap();
        let duration = packet["duration_time"]
            .as_str()
            .unwrap()
            .parse::<f64>()
            .unwrap();
        let grid = |frame| (f64::from(frame) * 100.0 / 15.0).round() / 100.0;
        assert!((pts - grid(i as u32)).abs() < 0.0001);
        assert!((pts + duration - grid(i as u32 + 1)).abs() < 0.0001);
    }
    assert!(
        fs::read(f.0.join(file))
            .unwrap()
            .windows(11)
            .any(|b| b == b"NETSCAPE2.0")
    );
    let raw = f.decode(file, None);
    let frame = 96 * 64 * 3;
    assert_eq!(raw.len(), frame * 7);
    let center = (32 * 96 + 48) * 3;
    assert!(
        raw[center] > 200 && raw[center + 1] < 10,
        "first sample must hit the red clip at 0.053 s; both adjacent grid times miss it"
    );
    assert!(
        raw[frame + center + 1] > 80,
        "second sample must be after the cut"
    );
    let unique = |bytes: &[u8]| {
        bytes[frame..2 * frame]
            .as_chunks::<3>()
            .0
            .iter()
            .copied()
            .collect::<BTreeSet<_>>()
            .len()
    };
    assert!((45..=64).contains(&unique(&raw)));
    assert!((90..=128).contains(&unique(&f.decode("large.gif", None))));
    let floyd = f.decode("floyd.gif", None);
    let atkinson = f.decode("atkinson.gif", None);
    assert_ne!(raw, floyd);
    assert_ne!(raw, atkinson);
    assert_ne!(floyd, atkinson);
}

#[test]
fn r2_export_presets_probe_containers_and_codecs() {
    let f = Fixture::new();
    f.save(&[("gradient", 0.0, 0.25)]);
    let pairs = [
        ("mp4", "auto", "h264"),
        ("mp4", "hevc", "hevc"),
        ("mp4", "av1", "av1"),
        ("mov", "h264", "h264"),
        ("mov", "hevc", "hevc"),
        ("mov", "pro_res", "prores"),
        ("mkv", "h264", "h264"),
        ("mkv", "hevc", "hevc"),
        ("mkv", "av1", "av1"),
        ("mkv", "vp9", "vp9"),
        ("webm", "vp9", "vp9"),
        ("webm", "av1", "av1"),
    ];
    for (container, codec, expected) in pairs {
        let name = format!("{container}-{codec}");
        let file = format!("{name}.{container}");
        f.export(
            &name,
            &[
                "--format", container, "--codec", codec, "--size", "96x64", "--fps", "24",
            ],
        );
        let p = f.probe(&file, &["-show_streams", "-show_format"]);
        let v = &p["streams"][0];
        assert_eq!(v["codec_name"], expected, "{file}");
        assert_eq!(v["r_frame_rate"], "24/1", "{file}");
        assert_eq!(p["streams"][1]["codec_type"], "audio", "{file}");
        let formats = p["format"]["format_name"].as_str().unwrap();
        let tag = if container == "mkv" {
            "matroska"
        } else {
            container
        };
        assert!(
            formats.split(',').any(|format| format == tag),
            "{file}: {formats}"
        );
        if matches!(container, "mkv" | "webm") {
            let header = fs::read(f.0.join(file)).unwrap();
            assert_eq!(&header[..4], &[0x1a, 0x45, 0xdf, 0xa3]);
            let doctype = tag.as_bytes();
            assert!(header[..64].windows(doctype.len()).any(|b| b == doctype));
        } else if container == "mov" {
            assert_eq!(p["format"]["tags"]["major_brand"], "qt  ");
        } else {
            assert_ne!(p["format"]["tags"]["major_brand"], "qt  ");
        }
    }
    for (res, w, h) in [("480p", 854, 480), ("4k", 3840, 2160)] {
        let file = format!("{res}.mp4");
        f.export(
            &file,
            &[
                "--res",
                res,
                "--fps",
                "30",
                "--to",
                "0.033",
                "--quality",
                "low",
            ],
        );
        let p = f.probe(&file, &["-show_streams"]);
        assert_eq!(p["streams"][0]["width"], w);
        assert_eq!(p["streams"][0]["height"], h);
    }
    let err = f
        .command(env!("CARGO_BIN_EXE_plastic"))
        .args(["export", "cut.plastic", "bad.mov", "--codec", "vp9"])
        .output()
        .unwrap();
    assert!(!err.status.success());
    assert!(!f.0.join("bad.mov").exists());
}

#[test]
fn r2_export_watermark_appears_only_in_the_documented_corner() {
    let f = Fixture::new();
    f.save(&[("black", 0.0, 10.0)]);
    let args = [
        "--size", "480x270", "--fps", "24", "--from", "5.75", "--to", "9.8",
    ];
    f.export("clean.mov", &args);
    f.export("marked.mov", &[&args[..], &["--watermark"]].concat());
    let selected = Some("select=eq(n\\,0)+eq(n\\,96)");
    let plain = f.decode("clean.mov", selected);
    let marked = f.decode("marked.mov", selected);
    let (w, h) = (480, 270);
    let plane = w * h * 3;
    assert_eq!(marked.len(), 2 * plane);
    assert_eq!(marked.len(), plain.len());
    assert!(plain.iter().all(|&p| p < 12));
    for i in 0..2 {
        let mut pixels = 0;
        for (j, (clean, marked)) in plain[i * plane..(i + 1) * plane]
            .as_chunks::<3>()
            .0
            .iter()
            .zip(marked[i * plane..(i + 1) * plane].as_chunks::<3>().0)
            .enumerate()
        {
            if marked[0].abs_diff(clean[0]) <= 30 {
                continue;
            }
            pixels += 1;
            let (x, y) = (j % w, j / w);
            if i == 0 {
                assert!(
                    (326..470).contains(&x) && (231..260).contains(&y),
                    "unexpected first-frame pixel at {x},{y}"
                );
            } else {
                assert!(
                    (10..155).contains(&x) && (10..40).contains(&y),
                    "unexpected second-frame pixel at {x},{y}"
                );
            }
        }
        assert!(
            pixels > 40,
            "sample {i} did not show the watermark ({pixels} changed pixels)"
        );
    }
}

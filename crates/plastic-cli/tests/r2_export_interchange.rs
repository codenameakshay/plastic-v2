use plastic_core::model::{
    Canvas, Content, Gain, Item, Marker, Media, MediaKind, Project, Track, TrackKind,
};
use plastic_core::time::Time;
use serde_json::{Value, json};
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        // Tests run in parallel threads; the counter keeps same-nanosecond fixtures apart.
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "plastic-r2-xml-{}-{n}-{}",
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
        let project = Project {
            id: "cut".into(),
            name: "A & B <edit>".into(),
            canvas: Canvas {
                width: 1920,
                height: 1080,
                fps: 24,
                sample_rate: 48000,
            },
            media: [
                (
                    "v".into(),
                    Media {
                        name: "A & B".into(),
                        path: "B roll #1.mov".into(),
                        kind: MediaKind::Video {
                            width: 96,
                            height: 64,
                            duration: sec(6.0),
                            has_audio: true,
                        },
                    },
                ),
                (
                    "a".into(),
                    Media {
                        name: "Sync".into(),
                        path: "sync.wav".into(),
                        kind: MediaKind::Audio { duration: sec(6.0) },
                    },
                ),
            ]
            .into(),
            tracks: vec![
                track(
                    "overlay",
                    TrackKind::Video,
                    vec![cut("Overlay", 1.5, 2.5, 0.5, None)],
                ),
                track(
                    "base",
                    TrackKind::Video,
                    vec![
                        cut("Cut & one", 0.5, 2.0, 1.25, Some(Gain::UNITY)),
                        cut("Cut two", 3.25, 4.5, 2.0, None),
                    ],
                ),
                track(
                    "sound",
                    TrackKind::Audio,
                    vec![Item {
                        content: Content::Audio {
                            media: "a".into(),
                            src_in: sec(0.25),
                            gain: Gain {
                                volume: 50,
                                ..Gain::UNITY
                            },
                            speed: Default::default(),
                        },
                        ..cut("Sync", 1.0, 4.0, 0.0, None)
                    }],
                ),
            ],
            provenance: None,
            markers: vec![Marker {
                id: "m".into(),
                at: sec(3.0),
                name: "Marker".into(),
            }],
        };
        project.save(&fixture.0.join("cut.plastic")).unwrap();
        for (name, source) in [
            ("B roll #1.mov", "color=red:s=96x64:r=24:d=6"),
            ("sync.wav", "sine=frequency=1000:duration=6"),
        ] {
            let mut ffmpeg = fixture.command("ffmpeg");
            ffmpeg.args(["-nostdin", "-v", "error", "-f", "lavfi", "-i", source]);
            if name.ends_with(".mov") {
                ffmpeg.args([
                    "-f",
                    "lavfi",
                    "-i",
                    "sine=frequency=600:duration=6",
                    "-c:v",
                    "libx264",
                    "-pix_fmt",
                    "yuv420p",
                    "-timecode",
                    "01:02:03:00",
                ]);
            }
            checked(ffmpeg.arg(fixture.0.join("cut.plastic").join(name)));
        }
        fixture
    }

    fn command(&self, bin: &str) -> Command {
        let mut cmd = Command::new(bin);
        cmd.current_dir(&self.0)
            .env("HOME", self.0.join("home"))
            .env("PLASTIC_LIBRARY", self.0.join("library"))
            .env("TMPDIR", &self.0);
        cmd
    }

    fn export(&self, args: &[&str]) -> Value {
        let output = checked(
            self.command(env!("CARGO_BIN_EXE_plastic"))
                .args(["export", "cut.plastic"])
                .args(args)
                .arg("--json"),
        );
        serde_json::from_slice(&output.stdout).unwrap()
    }

    fn xpath(&self, file: &str, expression: &str) -> String {
        String::from_utf8(
            checked(
                self.command("xmllint")
                    .args(["--nonet", "--xpath", expression, file]),
            )
            .stdout,
        )
        .unwrap()
        .trim()
        .to_owned()
    }

    fn mcp_export(&self, arguments: Value) -> Value {
        let mut child = self
            .command(env!("CARGO_BIN_EXE_plastic"))
            .arg("mcp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        writeln!(
            child.stdin.take().unwrap(),
            "{}",
            json!({
                "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                "params": {"name": "export_video", "arguments": arguments},
            })
        )
        .unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success(), "{output:?}");
        let reply: Value = serde_json::from_slice(&output.stdout).unwrap();
        let result = &reply["result"];
        assert_eq!(result["isError"], false, "{reply}");
        serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap()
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

fn sec(value: f64) -> Time {
    Time::from_secs_ms(value)
}

fn track(id: &str, kind: TrackKind, items: Vec<Item>) -> Track {
    Track {
        id: id.into(),
        name: id.into(),
        kind,
        visible: true,
        muted: false,
        locked: false,
        solo: false,
        unsupported: Default::default(),
        items,
    }
}

fn cut(name: &str, start: f64, end: f64, source: f64, audio: Option<Gain>) -> Item {
    Item {
        id: name.into(),
        name: name.into(),
        start: sec(start),
        end: sec(end),
        hidden: false,
        z_index: 0.0,
        unsupported: Default::default(),
        content: Content::Video {
            media: "v".into(),
            src_in: sec(source),
            audio,
            audio_source: None,
            look: Default::default(),
            speed: Default::default(),
        },
    }
}

fn seconds(value: &str) -> f64 {
    let value = value.strip_suffix('s').unwrap();
    if let Some((num, den)) = value.split_once('/') {
        num.parse::<f64>().unwrap() / den.parse::<f64>().unwrap()
    } else {
        value.parse().unwrap()
    }
}

#[test]
fn r2_export_fcpxml_round_trips_cut_timing() {
    let f = Fixture::new();
    let file = "edit.fcpxml";
    assert_eq!(f.export(&["edit", "--format", "fcpxml"])["clips"], 5);
    let mcp = f.mcp_export(json!({
        "project": "cut.plastic", "out": "mcp", "format": "fcpxml", "noWait": false,
    }));
    assert_eq!(mcp["out"], "mcp.fcpxml");
    assert_eq!(
        fs::read(f.0.join(file)).unwrap(),
        fs::read(f.0.join("mcp.fcpxml")).unwrap(),
    );
    checked(f.command("xmllint").args(["--nonet", "--noout", file]));
    if let Some(dtd) = std::env::var_os("PLASTIC_FCPXML_DTD") {
        checked(
            f.command("xmllint")
                .args(["--nonet", "--noout", "--dtdvalid"])
                .arg(dtd)
                .arg(file),
        );
    }
    let sequence = "/fcpxml/library/event/project/sequence";
    assert_eq!(f.xpath(file, "string(/fcpxml/@version)"), "1.10");
    assert_eq!(
        seconds(&f.xpath(file, &format!("string({sequence}/@duration)"))),
        4.5
    );
    assert_eq!(
        f.xpath(file, &format!("count({sequence}/spine//*[@ref])")),
        "5"
    );
    assert_eq!(
        f.xpath(file, &format!("count({sequence}/spine/gap)")),
        "2",
        "leading and middle gaps"
    );
    let marker = format!("{sequence}/spine/gap[marker/@value='Marker']");
    assert_eq!(
        seconds(&f.xpath(file, &format!("string({marker}/@offset)")))
            + seconds(&f.xpath(file, &format!("string({marker}/marker/@start)"))),
        3.0
    );
    assert_eq!(f.xpath(file, "count(//asset-clip[not(@ref = /fcpxml/resources/asset/@id)] | //audio[not(@ref = /fcpxml/resources/asset/@id)])"), "0");
    assert_eq!(
        f.xpath(
            file,
            "count(/fcpxml/resources/asset/media-rep[contains(@src,'B%20roll%20%231.mov')])"
        ),
        "1"
    );
    for (tag, name, lane, start, end, trim) in [
        ("asset-clip", "Cut & one", 0, 0.5, 2.0, 1.25),
        ("asset-clip", "Cut two", 0, 3.25, 4.5, 2.0),
        ("asset-clip", "Overlay", 1, 1.5, 2.5, 0.5),
        ("audio", "Cut & one", -2, 0.5, 2.0, 1.25),
        ("asset-clip", "Sync", -1, 1.0, 4.0, 0.25),
    ] {
        let clip = if lane == 0 {
            format!("{sequence}/spine/{tag}[@name='{name}' and not(@lane)]")
        } else {
            format!("{sequence}/spine/*/{tag}[@name='{name}' and @lane='{lane}']")
        };
        let attr = |path: &str, key| seconds(&f.xpath(file, &format!("string({path}/@{key})")));
        let mut timeline_in = attr(&clip, "offset");
        if lane != 0 {
            let parent = format!("{clip}/parent::*");
            timeline_in += attr(&parent, "offset") - attr(&parent, "start");
        }
        let source_ref = f.xpath(file, &format!("string({clip}/@ref)"));
        let asset = format!("/fcpxml/resources/asset[@id='{source_ref}']");
        let origin = attr(&asset, "start");
        assert_eq!(origin, if name == "Sync" { 0.0 } else { 3723.0 });
        assert_eq!(
            (
                timeline_in,
                timeline_in + attr(&clip, "duration"),
                attr(&clip, "start") - origin
            ),
            (start, end, trim)
        );
    }
}

#[test]
fn r2_export_premiere_preserves_tracks_and_copies_media() {
    let f = Fixture::new();
    let file = "edit.xml";
    let result = f.export(&["edit", "--format", "premiere", "--include-media"]);
    assert_eq!(result["media_directory"], "edit.media");
    if let Some(dtd) = std::env::var_os("PLASTIC_XMEML_DTD") {
        checked(
            f.command("xmllint")
                .args(["--nonet", "--noout", "--dtdvalid"])
                .arg(dtd)
                .arg(file),
        );
    }
    let sequence = "/xmeml/project/children/sequence";
    assert_eq!(f.xpath(file, "string(/xmeml/@version)"), "5");
    assert_eq!(
        f.xpath(file, &format!("string({sequence}/name)")),
        "A & B <edit>"
    );
    assert_eq!(
        f.xpath(file, &format!("string({sequence}/rate/timebase)")),
        "24"
    );
    assert_eq!(
        f.xpath(file, &format!("count({sequence}/media/video/track)")),
        "2"
    );
    assert_eq!(
        f.xpath(file, &format!("count({sequence}/media/audio/track)")),
        "2"
    );
    for (tag, index, name, start, end, source_in, source_out) in [
        ("video", 1, "Cut & one", 12, 48, 30, 66),
        ("video", 1, "Cut two", 78, 108, 48, 78),
        ("video", 2, "Overlay", 36, 60, 12, 36),
        ("audio", 2, "Cut & one", 12, 48, 30, 66),
        ("audio", 1, "Sync", 24, 96, 6, 78),
    ] {
        let clip = format!("{sequence}/media/{tag}/track[{index}]/clipitem[name='{name}']");
        let read = |node| {
            f.xpath(file, &format!("string({clip}/{node})"))
                .parse::<i32>()
                .unwrap()
        };
        assert_eq!(
            (read("start"), read("end"), read("in"), read("out")),
            (start, end, source_in, source_out)
        );
        assert_eq!(
            f.xpath(
                file,
                &format!("count({clip}/file[@id=//file[pathurl]/@id])")
            ),
            "1"
        );
    }
    assert_eq!(f.xpath(file, "count(//file[pathurl])"), "2");
    assert_eq!(
        f.xpath(file, &format!("string({sequence}/marker[name='Marker']/in)")),
        "72"
    );
    for (name, copy) in [
        ("B roll #1.mov", "2-B roll #1.mov"),
        ("sync.wav", "1-sync.wav"),
    ] {
        assert_eq!(
            fs::read(f.0.join("cut.plastic").join(name)).unwrap(),
            fs::read(f.0.join("edit.media").join(copy)).unwrap()
        );
        let uri = copy.replace(' ', "%20").replace('#', "%23");
        assert_eq!(
            f.xpath(
                file,
                &format!("count(//file/pathurl[contains(.,'/edit.media/{uri}')])")
            ),
            "1"
        );
    }
    let failed = f
        .command(env!("CARGO_BIN_EXE_plastic"))
        .args(["export", "cut.plastic", file, "--include-media"])
        .output()
        .unwrap();
    assert!(!failed.status.success());
    assert!(f.0.join(file).is_file());
}

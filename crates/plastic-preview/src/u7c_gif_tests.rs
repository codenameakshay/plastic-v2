use super::*;
use image::{AnimationDecoder, codecs::gif::GifDecoder};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::io::BufReader;
use std::path::Path;
use std::process::Command;

#[test]
fn gif_strip_drag_keeps_the_selection_in_the_edit_and_within_thirty_seconds() {
    let seconds = |n: i64| Time::from_millis(n * 1000);
    let edit = seconds(90);
    let original = (seconds(15), seconds(35));
    let min = seconds(1);
    assert_eq!(drag_range(original, RangeEdge::End, seconds(20), edit, min), (seconds(15), seconds(45)));
    assert_eq!(drag_range(original, RangeEdge::Start, seconds(-30), edit, min), (seconds(5), seconds(35)));
    assert_eq!(drag_range(original, RangeEdge::Start, seconds(90), edit, min), (seconds(34), seconds(35)));
    assert_eq!(drag_range(original, RangeEdge::Window, seconds(65), edit, min), (seconds(70), seconds(90)));
    assert_eq!(drag_range(original, RangeEdge::Window, seconds(-30), edit, min), (seconds(0), seconds(20)));
}

fn fixture(dir: &Path) -> Result<Project> {
    let (w, h) = (160, 90);
    let red = image::RgbaImage::from_pixel(w, h, image::Rgba([230, 0, 0, 255]));
    let gradient = image::RgbaImage::from_fn(w, h, |x, y| {
        image::Rgba([
            (255 * x / (w - 1)) as u8,
            (255 * y / (h - 1)) as u8,
            ((5 * x + 2 * y) % 256) as u8,
            255,
        ])
    });
    red.save(dir.join("red.png"))?;
    gradient.save(dir.join("gradient.png"))?;
    let look = plastic_core::model::Look::default();
    Ok(serde_json::from_value(json!({
        "id": "gif", "name": "GIF test",
        "canvas": { "width": w, "height": h, "fps": 24, "sample_rate": 48000 },
        "media": {
            "red": { "name": "Red", "path": "red.png", "type": "image", "width": w, "height": h },
            "gradient": { "name": "Gradient", "path": "gradient.png", "type": "image", "width": w, "height": h }
        },
        "tracks": [{ "id": "picture", "name": "Picture", "kind": "video", "visible": true,
            "muted": false, "items": [
                { "id": "red", "name": "Red", "type": "image", "media": "red", "start": "0.04s", "end": "0.06s", "look": &look },
                { "id": "gradient", "name": "Gradient", "type": "image", "media": "gradient", "start": "0.06s", "end": "0.8s", "look": &look }
            ]
        }]
    }))?)
}

fn output(program: &str, args: &[&str], file: &Path) -> Result<Vec<u8>> {
    let result = Command::new(program).args(args).arg(file).output()?;
    anyhow::ensure!(
        result.status.success(),
        "{program}: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    Ok(result.stdout)
}

fn decode(file: &Path) -> Result<Vec<u8>> {
    let decoder = GifDecoder::new(BufReader::new(std::fs::File::open(file)?))?;
    let mut pixels = Vec::new();
    for frame in decoder.into_frames() {
        pixels.extend(frame?.into_buffer().into_raw());
    }
    Ok(pixels)
}

#[test]
fn u7c_gif_worker_exports_chosen_range_and_encoding() -> Result<()> {
    let scratch = PreviewCache::new(true)?;
    let project = fixture(&scratch.path)?;
    project.save(&scratch.path)?;
    let mut settings = panels::ExportSettings::default();
    settings.destination = u7b_export_dialog::Destination::Gif;
    settings.gif.set_range("0.053, 0.481", project.duration())?;
    settings.apply_shortcut("f"); // 15 fps
    settings.apply_shortcut("s"); // 720p
    settings.gif.cycle_palette(); // 64 colors
    for _ in 0..2 {
        settings.gif.cycle_dither(); // None, after Atkinson
    }
    let render = |name: &str, settings: &panels::ExportSettings| -> Result<PathBuf> {
        let out = scratch
            .path
            .join(name)
            .with_extension(settings.destination.extension(settings.codec().extension()));
        assert_eq!(out.extension().unwrap(), "gif");
        let opts = ExportOptions {
            out: out.clone(),
            frames: None,
            codec: settings.codec(),
            bitrate_mbps: settings.bitrate(),
            repo_root: repo_root(),
            code_workers: 1,
            cancel: Default::default(),
            size: None,
            fps: None,
        };
        let mut job = ExportJob::start(
            project.clone(),
            scratch.path.clone(),
            opts,
            false,
            settings.mode(),
        );
        job.worker
            .take()
            .unwrap()
            .join()
            .expect("export worker panicked");
        assert_eq!(
            job.report().context("no export report")?.result,
            Ok(out.clone())
        );
        Ok(out)
    };
    let none = render("none", &settings)?;
    let probe: Value = serde_json::from_slice(&output(
        "ffprobe",
        &[
            "-v",
            "error",
            "-show_streams",
            "-show_packets",
            "-of",
            "json",
        ],
        &none,
    )?)?;
    let streams = probe["streams"].as_array().unwrap();
    assert_eq!(streams.len(), 1, "GIF must have no audio");
    assert_eq!(streams[0]["codec_name"], "gif");
    assert_eq!(streams[0]["width"], 1280);
    assert_eq!(streams[0]["height"], 720);
    let packets = probe["packets"].as_array().unwrap();
    assert_eq!(packets.len(), 7);
    for (packet, times) in packets
        .iter()
        .zip([0., 0.07, 0.13, 0.2, 0.27, 0.33, 0.4, 0.47].windows(2))
    {
        let pts = packet["pts_time"].as_str().unwrap().parse::<f64>()?;
        let duration = packet["duration_time"].as_str().unwrap().parse::<f64>()?;
        assert!((pts - times[0]).abs() < 0.0001);
        assert!((pts + duration - times[1]).abs() < 0.0001);
    }
    let infinite_loop = b"NETSCAPE2.0\x03\x01\x00\x00\x00";
    assert!(std::fs::read(&none)?.windows(infinite_loop.len()).any(|b| b == infinite_loop));
    let raw = decode(&none)?;
    let frame = 1280 * 720 * 4;
    let center = (360 * 1280 + 640) * 4;
    assert_eq!(raw.len(), frame * 7);
    assert!(
        raw[center] > 210 && raw[center + 1] < 20,
        "first frame must sample the red clip at 0.053 s: {:?}",
        &raw[center..center + 3]
    );
    assert!(
        raw[frame + center + 1] > 80,
        "the second frame must follow the cut"
    );
    let colors = |bytes: &[u8]| {
        bytes[frame..2 * frame]
            .as_chunks::<4>()
            .0
            .iter()
            .copied()
            .collect::<BTreeSet<_>>()
            .len()
    };
    assert!((45..=64).contains(&colors(&raw)));
    settings.gif.cycle_palette(); // 128 colors
    let larger = decode(&render("larger-palette", &settings)?)?;
    assert!((90..=128).contains(&colors(&larger)));
    settings.gif.cycle_dither(); // Floyd-Steinberg
    let floyd = decode(&render("floyd", &settings)?)?;
    settings.gif.cycle_dither(); // Atkinson
    let atkinson = decode(&render("atkinson", &settings)?)?;
    assert_ne!(larger, floyd);
    assert_ne!(larger, atkinson);
    assert_ne!(floyd, atkinson);
    Ok(())
}

#[test]
fn u7c_gif_range_keeps_last_valid_selection() -> Result<()> {
    let mut settings = GifSettings::default();
    let duration = Time::from_millis(65_000);
    assert_eq!(
        settings.range(duration),
        (Time::ZERO, Time::from_millis(30_000))
    );
    settings.set_range("35.125, 60.025", duration)?;
    for invalid in [
        "35",
        "NaN, 60",
        "-1, 0",
        "40, 40",
        "40, 39",
        "30, 60.001",
        "40, 66",
    ] {
        assert!(settings.set_range(invalid, duration).is_err(), "{invalid}");
        assert_eq!(
            settings.range(duration),
            (Time::from_millis(35_125), Time::from_millis(60_025))
        );
    }
    Ok(())
}

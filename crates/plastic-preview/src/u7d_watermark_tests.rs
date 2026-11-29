use super::*;
use plastic_render::export::ExportOptions;
use serde_json::json;
use std::path::Path;
use std::process::Command;

#[test]
fn u7d_comparison_shows_the_same_picture_with_and_without_the_mark() -> Result<()> {
    let source = image::RgbaImage::from_fn(640, 360, |x, y| {
        image::Rgba([(x / 4) as u8, (y / 8) as u8, 73, 255])
    });
    let frame = RenderImage::new([image::Frame::new(source)]);
    let [clean, marked] = comparison_images(&frame).context("missing comparison images")?;
    assert_eq!(clean.size(0), marked.size(0));
    let clean = clean.as_bytes(0).context("missing clean image")?;
    let marked = marked.as_bytes(0).context("missing marked image")?;
    assert_eq!(clean.len(), 320 * 128 * 4);
    assert_eq!(&clean[..4], &[80, 29, 73, 255]);
    assert_eq!(&clean[clean.len() - 4..], &[159, 44, 73, 255]);
    let changed: Vec<_> = clean.as_chunks::<4>().0.iter().zip(marked.as_chunks::<4>().0)
        .enumerate().filter_map(|(i, (a, b))| (a != b).then_some((i % 320, i / 320))).collect();
    assert!(changed.len() > 100, "the preview must show a visible watermark");
    assert!(changed.iter().all(|&(x, y)| x > 150 && y > 75), "only the bottom-right corner changes");
    Ok(())
}

fn fixture(dir: &Path) -> Result<Project> {
    image::RgbaImage::from_pixel(320, 180, image::Rgba([39, 76, 104, 255]))
        .save(dir.join("picture.png"))?;
    let project: Project = serde_json::from_value(json!({
        "id": "mark", "name": "Watermark export",
        "canvas": { "width": 320, "height": 180, "fps": 24, "sample_rate": 48000 },
        "media": { "p": { "name": "Picture", "path": "picture.png", "type": "image", "width": 320, "height": 180 } },
        "tracks": [{ "id": "picture", "name": "Picture", "kind": "video", "visible": true,
            "muted": false, "items": [{ "id": "still", "name": "Still", "type": "image",
                "start": "0s", "end": "3s", "media": "p", "look": plastic_core::model::Look::default()
            }]
        }]
    }))?;
    project.save(dir)?;
    Ok(project)
}

fn export_frame(settings: &panels::ExportSettings, project: &Project, dir: &Path, name: &str) -> Result<Vec<u8>> {
    let out = dir.join(name).with_extension(settings.destination.extension(settings.codec().extension()));
    let opts = ExportOptions {
        out: out.clone(),
        frames: Some(48..49),
        codec: settings.codec(),
        bitrate_mbps: settings.bitrate(),
        repo_root: repo_root(),
        code_workers: 1,
        cancel: Default::default(),
        size: None,
        fps: None,
    };
    let mut job = ExportJob::start(project.clone(), dir.to_owned(), opts, false, settings.mode());
    job.worker.take().unwrap().join().expect("export worker panicked");
    assert_eq!(job.report().context("no export report")?.result, Ok(out.clone()));
    let result = Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-i"]).arg(out)
        .args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "pipe:1"]).output()?;
    anyhow::ensure!(result.status.success(), "ffmpeg: {}", String::from_utf8_lossy(&result.stderr));
    Ok(result.stdout)
}

#[test]
fn u7d_keep_watermark_changes_decoded_video_and_gif() -> Result<()> {
    let scratch = PreviewCache::new(true)?;
    let project = fixture(&scratch.path)?;
    let mut settings = panels::ExportSettings::default();
    settings.gif.set_range("2, 2.1", project.duration())?;
    for (name, width, height) in [("h264", 320, 180), ("av1", 320, 180), ("gif", 854, 480)] {
        match name {
            "av1" => { settings.cycle_codec(); settings.cycle_codec(); }
            "gif" => settings.destination = u7b_export_dialog::Destination::Gif,
            _ => {}
        }
        let clean = export_frame(&settings, &project, &scratch.path, &format!("{name}-clean"))?;
        settings.toggle_watermark();
        let marked = export_frame(&settings, &project, &scratch.path, &format!("{name}-marked"))?;
        settings.toggle_watermark();
        assert_eq!(clean.len(), width * height * 3, "{name}: clean frame size");
        assert_eq!(marked.len(), clean.len(), "{name}: marked frame size");
        assert!(clean.as_chunks::<3>().0.iter().all(|pixel| pixel[0].abs_diff(39) < 20),
            "{name}: the disabled option must leave the picture clean");
        let changes: Vec<_> = clean.as_chunks::<3>().0.iter().zip(marked.as_chunks::<3>().0).enumerate()
            .filter_map(|(i, (a, b))| (b[0] > a[0].saturating_add(40)).then_some((i % width, i / width)))
            .collect();
        assert!(changes.len() > 30, "{name}: the enabled option must mark the file");
        assert!(changes.iter().all(|&(x, y)| x > width / 2 && y > 3 * height / 4),
            "{name}: mark must only affect the bottom-right corner at two seconds");
    }
    Ok(())
}

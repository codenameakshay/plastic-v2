use super::*;
use plastic_core::time::Time;
use plastic_media::encode::Codec;
use serde_json::json;
use std::fs;

fn fixture(dir: &Path) -> Result<Project> {
    image::RgbaImage::from_pixel(192, 108, image::Rgba([220, 30, 30, 255]))
        .save(dir.join("picture.png"))?;
    let tick = Time::from_millis(1_000).0;
    let project: Project = serde_json::from_value(json!({
        "id": "test", "name": "My edit",
        "canvas": { "width": 192, "height": 108, "fps": 24, "sample_rate": 48000 },
        "media": { "p": { "name": "Picture", "path": "picture.png", "type": "image", "width": 192, "height": 108 } },
        "tracks": [{ "id": "picture", "name": "Picture", "kind": "video", "visible": true, "muted": false, "items": [{
            "id": "still", "name": "Still", "type": "image", "start": tick / 2, "end": tick,
            "media": "p", "look": { "transform": { "x": 0, "y": 0, "scale": 1, "rotation": 0 } }
        }]}]
    }))?;
    project.save(dir)?;
    Ok(project)
}

fn opts(out: PathBuf) -> ExportOptions {
    ExportOptions {
        out,
        frames: None,
        bitrate_mbps: 4,
        repo_root: repo_root(),
        code_workers: 1,
        cancel: Default::default(),
        codec: Codec::H264,
        size: None,
        fps: None,
    }
}

fn finish(
    project: Project, dir: &Path, opts: ExportOptions, mode: ExportMode, replace: bool,
) -> Result<ExportReport> {
    let mut job = ExportJob::start(project, dir.to_owned(), opts, replace, mode);
    job.worker.take().unwrap().join().expect("export worker panicked");
    job.report().context("no export report")
}

#[test]
fn u7b_final_cut_exports_editable_timing_and_optional_media() -> Result<()> {
    let scratch = PreviewCache::new(true)?;
    let project = fixture(&scratch.path)?;
    for include_media in [false, true] {
        let destination = Destination::FinalCut;
        let stem = if include_media { "copied" } else { "linked" };
        let out = scratch.path.join(stem).with_extension(destination.extension("mp4"));
        assert_eq!(out.extension().unwrap(), "fcpxml");
        let mode = ExportMode::new(destination, include_media);
        let report = finish(project.clone(), &scratch.path, opts(out.clone()), mode, false)?;
        assert_eq!(report.result, Ok(out.clone()));
        let xml = fs::read_to_string(&out)?;
        assert!(xml.contains("<fcpxml version=\"1.10\">") && xml.contains("offset=\"1/2s\""), "{xml}");
        let media = out.with_extension("media");
        if include_media {
            assert!(xml.contains("copied.media/1-picture.png"), "{xml}");
            assert_eq!(fs::read(media.join("1-picture.png"))?, fs::read(scratch.path.join("picture.png"))?);
            let before = fs::read(&out)?;
            let collision = finish(project.clone(), &scratch.path, opts(out.clone()), mode, false)?;
            assert!(collision.result.is_err());
            assert_eq!(fs::read(&out)?, before);
        } else {
            assert!(xml.contains("/picture.png"), "{xml}");
            assert!(!media.exists());
        }
    }
    Ok(())
}

#[test]
fn u7b_premiere_exports_an_editable_sequence_and_media() -> Result<()> {
    let scratch = PreviewCache::new(true)?;
    let project = fixture(&scratch.path)?;
    let destination = Destination::Premiere;
    assert!(destination.import_steps().iter().any(|(title, detail)| *title == "Open Sequence" && detail.contains("Double-click the imported sequence")));
    let out = scratch.path.join("edit").with_extension(destination.extension("mp4"));
    assert_eq!(out.extension().unwrap(), "xml");
    let report = finish(project, &scratch.path, opts(out.clone()), ExportMode::new(destination, true), false)?;
    assert_eq!(report.result, Ok(out.clone()));
    let xml = fs::read_to_string(&out)?;
    assert!(xml.contains("<xmeml version=\"5\">") && xml.contains("<sequence"), "{xml}");
    assert!(xml.contains("<start>12</start><end>24</end>") && xml.contains("edit.media/1-picture.png"), "{xml}");
    assert_eq!(fs::read(out.with_extension("media").join("1-picture.png"))?, fs::read(scratch.path.join("picture.png"))?);
    Ok(())
}

#[test]
fn u7b_timeline_export_cancellation_follows_mode_not_filename_suffix() -> Result<()> {
    let scratch = PreviewCache::new(true)?;
    let project = fixture(&scratch.path)?;
    for (destination, name) in [(Destination::FinalCut, "final-cut"), (Destination::Premiere, "premiere")] {
        for (include_media, extension, expected) in [(false, "fcpxml", true), (true, "mp4", false)] {
            let stem = format!("{name}-{}", if include_media { "copied" } else { "linked" });
            let out = scratch.path.join(stem).with_extension(extension);
            let mode = ExportMode::new(destination, include_media);
            let mut job = ExportJob::start(project.clone(), scratch.path.clone(), opts(out.clone()), false, mode);

            assert_eq!(job.can_cancel(), expected, "{name}, include_media={include_media}, out={out:?}");
            job.worker.take().unwrap().join().expect("export worker panicked");
            assert_eq!(job.report().context("no export report")?.result, Ok(out));
        }
    }
    Ok(())
}

#[test]
fn u7b_video_presets_encode_the_selected_container_and_codec() -> Result<()> {
    let scratch = PreviewCache::new(true)?;
    let project = fixture(&scratch.path)?;
    let s = &mut panels::ExportSettings::default();
    for (extension, candidates) in [
        ("mp4", &[("AV1", "av1"), ("Auto", "h264")][..]),
        ("mov", &[("HEVC", "hevc"), ("Auto", "h264")][..]),
        ("mkv", &[("HEVC", "hevc"), ("VP9", "vp9"), ("AV1", "av1"), ("Auto", "h264")][..]),
        ("webm", &[("AV1", "av1"), ("Auto", "vp9")][..]),
    ] {
        for (label, expected) in candidates {
            for _ in 0..5 {
                if s.codec_label() == *label { break; }
                s.cycle_codec();
            }
            assert_eq!(s.codec_label(), *label);
            assert_eq!(s.codec().extension(), extension);
            let out = scratch.path.join(format!("{label}.{extension}"));
            let mut options = opts(out.clone());
            options.codec = s.codec();
            options.frames = Some(12..14);
            let report = finish(project.clone(), &scratch.path, options, s.mode(), false)?;
            assert_eq!(report.result, Ok(out.clone()));
            let result = std::process::Command::new("ffprobe")
                .args(["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=codec_name", "-of", "csv=p=0"])
                .arg(&out).output()?;
            assert!(result.status.success());
            assert_eq!(std::str::from_utf8(&result.stdout)?.trim(), *expected, "{out:?}");
        }
        s.cycle_format();
    }
    Ok(())
}

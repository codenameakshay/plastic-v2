use super::*;
use plastic_core::model::{Gain, Media, MediaKind, Speed};

#[test]
fn trimmed_audio_save_exports_only_the_source_window_without_overwriting() -> Result<()> {
    let tmp = std::env::temp_dir().join(format!("w2-save-{}", std::process::id()));
    std::fs::create_dir(&tmp)?;
    struct Scratch(PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
    }
    let tmp = Scratch(tmp);
    let input = tmp.0.join("source.wav");
    let made = std::process::Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-f", "lavfi", "-i",
            "aevalsrc=if(lt(t\\,1)\\,0\\,0.5*sin(2*PI*440*t)):s=48000:d=3", "-c:a", "pcm_s16le"])
        .arg(&input).output()?;
    assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));
    let mut project = crate::tests::project();
    let secs = |value: i64| Time::from_millis(value * 1000);
    project.media.insert("source".into(), Media {
        name: "Three seconds".into(), path: input,
        kind: MediaKind::Audio { duration: secs(3) },
    });
    let item = &mut project.tracks[0].items[0];
    item.start = secs(8);
    item.end = secs(9);
    item.content = Content::Audio {
        media: "source".into(), src_in: secs(1), speed: Speed::default(), gain: Gain::UNITY,
    };
    let mut save = MediaSave::clip(&project, &tmp.0, &project.tracks[0].items[0]).unwrap();
    save.pin_project_source(&tmp.0)?;
    // The confirmation belongs to the opened source, even if another file takes its name.
    std::fs::rename(tmp.0.join("source.wav"), tmp.0.join("original.wav"))?;
    std::fs::write(tmp.0.join("source.wav"), b"new unrelated source")?;
    let out = tmp.0.join("clip.wav");
    save.write(&out)?;
    let probe = plastic_media::probe::probe(&out)?;
    assert_eq!(probe.duration, 1.);
    assert!(probe.video.is_none());
    let decoded = std::process::Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-i"]).arg(&out)
        .args(["-f", "s16le", "-"]).output()?;
    assert!(decoded.status.success());
    assert_eq!(decoded.stdout.len(), 48_000 * 2);
    assert!(decoded.stdout.as_chunks::<2>().0.iter().take(48)
        .any(|&x| i16::from_le_bytes(x).unsigned_abs() > 1000));
    let before = std::fs::read(&out)?;
    assert!(save.write(&out).is_err());
    assert_eq!(std::fs::read(out)?, before);
    Ok(())
}

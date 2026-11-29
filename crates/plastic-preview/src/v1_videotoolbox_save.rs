use super::*;

#[test]
fn v1_videotoolbox_save_can_replay_a_pinned_video_range() -> Result<()> {
    struct Scratch(PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let tmp = std::env::temp_dir().join(format!("plastic-v1-save-{}", std::process::id()));
    std::fs::create_dir(&tmp)?;
    let tmp = Scratch(tmp);
    let input = tmp.0.join("source.mov");
    let made = std::process::Command::new("ffmpeg")
        .args([
            "-nostdin",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=s=320x180:r=12:d=3",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=48000:duration=3",
            "-c:v",
            "libx264",
            "-threads",
            "2",
            "-c:a",
            "pcm_s16le",
        ])
        .arg(&input)
        .output()?;
    assert!(
        made.status.success(),
        "{}",
        String::from_utf8_lossy(&made.stderr)
    );

    let mut save = MediaSave {
        input: input.clone(),
        range: Some((Time::from_millis(1000), Time::from_millis(2000), false)),
        proof_source: None,
    };
    save.pin_project_source(&tmp.0)?;
    std::fs::rename(&input, tmp.0.join("original.mov"))?;
    std::fs::write(&input, b"not the pinned file")?;
    for name in ["first.mp4", "replayed.mp4"] {
        let output = tmp.0.join(name);
        save.write(&output)?;
        let idx = plastic_media::probe::pts_index(&output)?;
        assert_eq!(idx.len(), 12);
        assert_eq!(idx.time(0), Time::ZERO);
        let info = plastic_media::probe::probe(&output)?;
        assert_eq!(info.video.unwrap().codec, "h264");
        let audio = info.audio.unwrap();
        assert_eq!(audio.codec, "aac");
        assert_eq!(audio.sample_rate, 48000);
    }
    Ok(())
}

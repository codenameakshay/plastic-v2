use super::*;
use std::path::PathBuf;

#[test]
fn silent_video_has_three_timed_shots() -> Result<()> {
    let scratch = Scratch::new()?;
    let source = scratch.path().join("shots.mp4");
    let output = scratch.command("ffmpeg")
        .args(["-nostdin", "-v", "error",
            "-f", "lavfi", "-i", "color=black:s=320x180:r=20:d=0.75",
            "-f", "lavfi", "-i", "color=white:s=320x180:r=20:d=1.25",
            "-f", "lavfi", "-i", "color=black:s=320x180:r=20:d=1.5",
            "-filter_complex", "[0:v][1:v][2:v]concat=n=3:v=1:a=0",
            "-an", "-c:v", "libx264", "-pix_fmt", "yuv420p"])
        .arg(&source).output()?;
    ensure!(output.status.success(), "fixture: {}", String::from_utf8_lossy(&output.stderr));
    assert!(crate::probe::probe(&source)?.audio.is_none());
    assert_eq!(scene_segments(&source)?, [0.0..0.75, 0.75..2.0, 2.0..3.5]);
    Ok(())
}

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Result<Self> {
        let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_nanos();
        let path = std::env::temp_dir().join(format!("plastic-scenes-{}-{nonce}", std::process::id()));
        std::fs::create_dir(&path)?;
        Ok(Self(path))
    }

    fn path(&self) -> &Path {
        &self.0
    }

    fn command(&self, name: &str) -> Command {
        let mut cmd = Command::new(name);
        cmd.env("HOME", &self.0).env("PLASTIC_LIBRARY", self.0.join("library"));
        cmd
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

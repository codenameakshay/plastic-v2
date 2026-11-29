//! A preview range must play clip audio effects at the level the full export does.
use std::path::Path;
use std::process::Command;

fn run(cmd: &mut Command) -> Vec<u8> {
    let out = cmd.output().unwrap();
    assert!(out.status.success(), "{cmd:?}: {}", String::from_utf8_lossy(&out.stderr));
    out.stdout
}

fn rms_db(file: &Path, from: &str) -> f64 {
    let pcm = run(Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-ss", from, "-i"]).arg(file)
        .args(["-t", "1.5", "-map", "0:a:0", "-ac", "1", "-f", "s16le", "pipe:1"]));
    let samples: Vec<f64> = pcm.as_chunks::<2>().0.iter().map(|b| f64::from(i16::from_le_bytes(*b)) / 32768.0).collect();
    10.0 * (samples.iter().map(|s| s * s).sum::<f64>() / samples.len() as f64).log10()
}

#[test]
fn preview_range_plays_volume_keys_at_the_export_level() {
    let dir = std::env::temp_dir().join(format!("plastic-profx-preview-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for folder in ["home", "library"] {
        std::fs::create_dir_all(dir.join(folder)).unwrap();
    }
    run(Command::new("ffmpeg").current_dir(&dir).args(["-nostdin", "-v", "error", "-f", "lavfi", "-i", "color=c=gray:s=320x180:r=30:d=4",
        "-f", "lavfi", "-i", "sine=f=440:d=4", "-pix_fmt", "yuv420p", "-c:a", "aac", "clip.mp4"]));
    let plastic = || {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_plastic"));
        cmd.current_dir(&dir).env("HOME", dir.join("home")).env("PLASTIC_LIBRARY", dir.join("library"));
        cmd
    };
    run(plastic().args(["new", "clip.mp4", "-o", "cut.plastic"]));
    run(plastic().args(["audio", "fx", "cut.plastic", "clip", "--volume-keys", r#"[{"time":0,"value":100},{"time":4,"value":0}]"#]));
    run(plastic().args(["preview", "cut.plastic", "--from", "2", "--to", "4", "--out", "range.mp4"]));
    run(plastic().args(["export", "cut.plastic", "full.mp4"]));
    let (range, full) = (rms_db(&dir.join("range.mp4"), "0.2"), rms_db(&dir.join("full.mp4"), "2.2"));
    assert!((range - full).abs() < 1.0, "preview range {range:.1} dB, export {full:.1} dB");
    std::fs::remove_dir_all(&dir).unwrap();
}

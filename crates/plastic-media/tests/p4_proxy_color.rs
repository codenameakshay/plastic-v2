use plastic_core::{
    model::{Canvas, Media, MediaKind, Project},
    time::Time,
};
use plastic_media::proxy::{self, ProxyStatus};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn checked(cmd: &mut Command) -> Output {
    let out = cmd.output().unwrap();
    assert!(
        out.status.success(),
        "{cmd:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    out
}

fn rgb(path: &Path) -> Vec<u8> {
    checked(
        Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-threads", "2", "-i"])
            .arg(path)
            .args([
                "-filter_threads", "1", "-threads", "1", "-pix_fmt", "rgb24", "-f", "rawvideo", "-",
            ]),
    )
    .stdout
}

#[test]
fn p4_untagged_prores_proxy_preserves_decoded_color() {
    let root = checked(Command::new("mktemp").args(["-d", "-t", "plastic-p4-proxy-color"]));
    let scratch = Scratch(String::from_utf8(root.stdout).unwrap().trim().into());
    let bundle = scratch.0.join("color.plastic");
    fs::create_dir(&bundle).unwrap();
    let mut mismatches = Vec::new();
    for color in ["red", "blue"] {
        let source = scratch.0.join(format!("{color}.mp4"));
        checked(
            Command::new("ffmpeg")
                .args([
                    "-nostdin", "-v", "error", "-f", "lavfi", "-i",
                    &format!("color={color}:s=1440x810:r=24"),
                    "-frames:v", "2", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-threads", "1",
                ])
                .arg(&source),
        );
        let tags = checked(
            Command::new("ffprobe")
                .args([
                    "-v", "error", "-select_streams", "v:0", "-show_entries", "stream=color_space",
                    "-of", "default=nw=1:nk=1",
                ])
                .arg(&source),
        );
        assert_eq!(String::from_utf8(tags.stdout).unwrap().trim(), "unknown");
        let project = Project {
            id: "p4-proxy-color".into(),
            name: "Proxy color test".into(),
            canvas: Canvas { width: 1440, height: 810, fps: 24, sample_rate: 48000 },
            media: [(
                color.into(),
                Media {
                    name: format!("{color}.mp4"),
                    path: source.clone(),
                    kind: MediaKind::Video {
                        width: 1440,
                        height: 810,
                        duration: Time::from_millis(83),
                        has_audio: false,
                    },
                },
            )]
            .into(),
            tracks: vec![],
            markers: vec![],
            provenance: None,
        };
        let ProxyStatus::Ready { path, .. } = proxy::build(&project, &bundle, color, 1080, false).unwrap()
        else {
            panic!("{color} proxy not ready");
        };
        let expected = rgb(&source);
        let actual = rgb(&path);
        assert_eq!(expected.len(), 1440 * 810 * 3 * 2);
        assert_eq!(actual.len(), expected.len());
        for (idx, (src, dst)) in expected
            .as_chunks::<3>()
            .0
            .iter()
            .zip(actual.as_chunks::<3>().0)
            .enumerate()
        {
            if src.iter().zip(dst).any(|(&a, &b)| a.abs_diff(b) > 3) {
                mismatches.push(format!("{color} pixel {idx}: source {src:?}, proxy {dst:?}"));
                break;
            }
        }
    }
    assert!(mismatches.is_empty(), "{}", mismatches.join("\n"));
}

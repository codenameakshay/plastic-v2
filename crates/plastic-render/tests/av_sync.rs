use plastic_core::model::{
    Canvas, Content, Gain, Item, Media, MediaKind, Project, Speed, Track, TrackKind,
};
use plastic_core::time::Time;
use plastic_media::encode::Codec;
use plastic_render::export::{ExportOptions, export};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const RATE: u32 = 48_000;
const SEARCH: usize = 2_048;
const WINDOW: usize = 4_096;
const ONSETS: [usize; 3] = [4_821, 79_578, 109_578];

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn click_track(path: &Path) -> Vec<i16> {
    let mut state = 12345_u32;
    let mut filtered = 0_i32;
    let samples: Vec<i16> = (0..RATE as usize * 3)
        .map(|i| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            filtered = (3 * filtered + i32::from((state >> 16) as i16)) / 4;
            if ONSETS
                .iter()
                .any(|&start| (start..start + 2_800).contains(&i))
            {
                filtered as i16
            } else {
                0
            }
        })
        .collect();
    let bytes = samples.len() as u32 * 2;
    let mut wav = b"RIFF".to_vec();
    wav.extend((36 + bytes).to_le_bytes());
    wav.extend(b"WAVEfmt \x10\x00\x00\x00\x01\x00\x01\x00");
    wav.extend(RATE.to_le_bytes());
    wav.extend((RATE * 2).to_le_bytes());
    wav.extend(b"\x02\x00\x10\x00data");
    wav.extend(bytes.to_le_bytes());
    wav.extend(samples.iter().flat_map(|s| s.to_le_bytes()));
    fs::write(path, wav).unwrap();
    samples
}

fn clip(id: &str, start: u64, end: u64, source: u64) -> Item {
    Item {
        id: id.into(),
        name: id.into(),
        start: Time::of_sample(start, RATE),
        end: Time::of_sample(end, RATE),
        content: Content::Audio {
            media: "voice".into(),
            src_in: Time::of_sample(source, RATE),
            gain: Gain::UNITY,
            speed: Speed::default(),
        },
        unsupported: Default::default(),
        hidden: false,
        z_index: 0.0,
    }
}

fn probe(path: &Path, stream: &str, fields: &str) -> String {
    let stream = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            stream,
            "-show_entries",
            fields,
            "-of",
            "csv=p=0",
        ])
        .arg(path)
        .output()
        .unwrap();
    assert!(
        stream.status.success(),
        "ffprobe failed: {:?}",
        stream.stderr
    );
    String::from_utf8(stream.stdout).unwrap().trim().into()
}

fn decode(path: &Path) -> Vec<i16> {
    assert_eq!(
        probe(path, "v:0", "stream=start_pts"),
        "0",
        "video starts at a nonzero PTS"
    );
    assert_eq!(
        probe(path, "a:0", "stream=codec_name,sample_rate,start_pts"),
        "aac,48000,0",
        "expected 48 kHz AAC starting at zero"
    );
    let output = Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-xerror", "-i"])
        .arg(path)
        .args([
            "-map",
            "0:a:0",
            "-af",
            "pan=mono|c0=c0",
            "-f",
            "s16le",
            "pipe:1",
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let (samples, tail) = output.stdout.as_chunks::<2>();
    assert!(tail.is_empty(), "expected whole 16-bit PCM samples");
    samples.iter().copied().map(i16::from_le_bytes).collect()
}

fn assert_lag_zero(label: &str, reference: &[i16], decoded: &[i16], offset: usize) {
    let dot = |a: &[i16], b: &[i16]| {
        a.iter()
            .zip(b)
            .map(|(&a, &b)| f64::from(a) * f64::from(b))
            .sum::<f64>()
    };
    let reference_energy = dot(reference, reference);
    let (lag, score) = (0..=2 * SEARCH)
        .map(|shift| {
            let start = offset + shift;
            let observed = &decoded[start..start + reference.len()];
            let energy = dot(observed, observed);
            let score = if energy == 0.0 {
                0.0
            } else {
                dot(reference, observed) / (reference_energy * energy).sqrt()
            };
            (shift as isize - SEARCH as isize, score)
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap();
    assert!(score > 0.9, "{label}: weak match (r={score})");
    assert_eq!(lag, 0, "{label}: lag at 48 kHz");
}

#[test]
fn full_and_range_aac_match_source_at_zero_samples() {
    let path = std::env::temp_dir().join(format!("plastic-av-sync-{}", std::process::id()));
    fs::create_dir(&path).unwrap();
    let dir = Scratch(path);
    let source = click_track(&dir.0.join("voice.wav"));
    let mut project = Project {
        id: "av-sync".into(),
        name: "av-sync".into(),
        canvas: Canvas {
            width: 32,
            height: 32,
            fps: 60,
            sample_rate: RATE,
        },
        media: Default::default(),
        tracks: vec![],
        markers: vec![],
        provenance: None,
    };
    project.media.insert(
        "voice".into(),
        Media {
            name: "voice".into(),
            path: "voice.wav".into(),
            kind: MediaKind::Audio {
                duration: Time::from_millis(3000),
            },
        },
    );
    project.tracks.push(Track {
        unsupported: Default::default(),
        id: "voice".into(),
        name: "Voice".into(),
        kind: TrackKind::Audio,
        visible: true,
        muted: false,
        locked: false,
        solo: false,
        items: vec![
            clip("intro", 0, 12_345, 4_789),
            clip("main", 12_345, 76_800, 67_891),
        ],
    });
    for (label, frames, timeline_start, timeline_end, source_start) in [
        ("full", None, 0, 76_800, 4_789),
        ("range", Some(30..90), 24_000, 72_000, 79_546),
    ] {
        let out = dir.0.join(format!("{label}.mp4"));
        let opts = ExportOptions {
            out: out.clone(),
            frames,
            bitrate_mbps: 1,
            repo_root: PathBuf::from("."),
            code_workers: 1,
            cancel: Default::default(),
            codec: Codec::H264,
            size: None,
            fps: None,
        };
        export(&project, &dir.0, &opts, &mut |_, _, _| {}).unwrap();
        let mut decoded = vec![0; SEARCH];
        decoded.extend(decode(&out));
        assert!(
            decoded.len() >= SEARCH + timeline_end - timeline_start,
            "{label}: truncated decoded AAC"
        );
        assert_lag_zero(
            &format!("{label} start"),
            &source[source_start..source_start + WINDOW],
            &decoded,
            0,
        );
        assert_lag_zero(
            &format!("{label} later"),
            &source[109_546..109_546 + WINDOW],
            &decoded,
            54_000 - timeline_start,
        );
    }
}

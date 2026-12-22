//! Point and face tracking with embedded Vision helpers, cached per source in `.plastic/tracking`.
use crate::cancel::Cancel;
use crate::probe::{PtsIndex, pts_index_cached};
use crate::stabilize::{compile_helper, lines};
use crate::visual_insights::{Scratch, SourceStamp, private_dir};
use anyhow::{Context, Result, ensure};
use plastic_core::fx::PointRef;
use plastic_core::time::Time;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

const POINT_HELPER: &str = include_str!("../../../tools/vision/track_point.swift");
const FACE_HELPER: &str = include_str!("../../../tools/vision/faces.swift");
/// These name the saved tracks. Replace one when its helper gives other numbers for the same video.
const POINT_TRACKS: &str = "844c4ee53a6185a75713c6ce7051c0a014da510ea75fdfe05dbbbf5fbf304eae";
const FACE_TRACKS: &str = "15cdf81bde169b2c5c6ee247a0bd62112e0187a5fbdf6597935e485f9f1a5537";
/// A face missing for at most this many frames between detections keeps the earlier boxes.
const FACE_GAP: usize = 6;

#[derive(Debug, Clone, Copy, Deserialize, Serialize)]
struct PointLine {
    x: f64,
    y: f64,
    tracked: bool,
}

/// A point's path through every source frame, source-normalised with y down.
#[derive(Debug, Deserialize, Serialize)]
pub struct PointTrack {
    index: PtsIndex,
    frames: Vec<PointLine>,
}

/// Source seconds of the first and last frame of a run where the point was lost.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Lost {
    pub from: f64,
    pub to: f64,
}

impl PointTrack {
    /// The point at source time `at`. A lost frame holds the last good position before it, or the
    /// first one after it when the track starts lost.
    pub fn at(&self, at: Time) -> [f64; 2] {
        let i = self.index.nearest(at).min(self.frames.len().saturating_sub(1));
        let good = self.frames[..=i].iter().rev().chain(&self.frames[i + 1..]).find(|f| f.tracked);
        good.or(self.frames.get(i)).map_or([0.5, 0.5], |f| [f.x, f.y])
    }

    pub fn frames(&self) -> usize {
        self.frames.len()
    }

    pub fn tracked_frames(&self) -> usize {
        self.frames.iter().filter(|f| f.tracked).count()
    }

    pub fn lost(&self) -> Vec<Lost> {
        let mut out: Vec<Lost> = Vec::new();
        let mut previous_lost = false;
        for (i, frame) in self.frames.iter().enumerate() {
            let at = self.index.time(i).secs();
            if !frame.tracked {
                match out.last_mut() {
                    Some(run) if previous_lost => run.to = at,
                    _ => out.push(Lost { from: at, to: at }),
                }
            }
            previous_lost = !frame.tracked;
        }
        out
    }

    fn valid(&self) -> bool {
        self.index.is_valid() && self.index.len() == self.frames.len() && self.frames.iter().any(|f| f.tracked)
            && self.frames.iter().all(|f| f.x.is_finite() && f.y.is_finite())
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
struct FaceLine {
    faces: Vec<[f64; 4]>,
}

/// Face boxes per source frame: `[x0, y0, x1, y1]`, source-normalised with y down, largest first.
#[derive(Debug, Deserialize, Serialize)]
pub struct Faces {
    index: PtsIndex,
    frames: Vec<FaceLine>,
}

impl Faces {
    pub fn at(&self, at: Time) -> &[[f64; 4]] {
        self.frames.get(self.index.nearest(at)).map_or(&[], |f| &f.faces)
    }

    pub fn frames(&self) -> usize {
        self.frames.len()
    }

    pub fn frames_with_faces(&self) -> usize {
        self.frames.iter().filter(|f| !f.faces.is_empty()).count()
    }

    pub fn most_faces(&self) -> usize {
        self.frames.iter().map(|f| f.faces.len()).max().unwrap_or(0)
    }

    fn valid(&self) -> bool {
        self.index.is_valid() && self.index.len() == self.frames.len()
            && self.frames.iter().all(|f| f.faces.len() <= 4 && f.faces.iter().flatten().all(|v| v.is_finite()))
    }
}

/// A detector miss must not unblur a face: each box that no detection in the next frame replaces
/// is carried forward, for up to `FACE_GAP` frames, whatever the other faces do. One detection
/// replaces one box, the one it covers most, so a seen face cannot end the hold of a face beside it.
fn fill_gaps(frames: &mut [FaceLine]) {
    let shared = |a: &[f64; 4], b: &[f64; 4]| (a[2].min(b[2]) - a[0].max(b[0])).max(0.0) * (a[3].min(b[3]) - a[1].max(b[1])).max(0.0);
    let mut held: Vec<([f64; 4], usize)> = Vec::new();
    for frame in frames {
        for seen in &frame.faces {
            let best = held.iter().enumerate().map(|(i, (face, _))| (i, shared(face, seen)))
                .filter(|(_, area)| *area > 0.0).max_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((i, _)) = best { held.remove(i); }
        }
        held = held.into_iter().filter(|(_, age)| *age < FACE_GAP).map(|(face, age)| (face, age + 1)).collect();
        let seen = frame.faces.len();
        frame.faces.extend(held.iter().map(|(face, _)| *face).take(4usize.saturating_sub(seen)));
        held = frame.faces[..seen].iter().map(|face| (*face, 0)).chain(held).collect();
    }
}

fn cache_path(project: &Path, source: &Path, kind: &str, version: &str, settings: &str) -> Result<PathBuf> {
    cache_path_with(project, source, kind, version, settings, false)
}

/// `legacy` rebuilds the key used before stamps dropped the device number, with the current device.
fn cache_path_with(project: &Path, source: &Path, kind: &str, version: &str, settings: &str, legacy: bool) -> Result<PathBuf> {
    let abs = source.canonicalize().context("resolve tracking source")?;
    let mut stamp = serde_json::to_string(&SourceStamp::read(&abs)?)?;
    if legacy {
        let device = std::os::unix::fs::MetadataExt::dev(&abs.metadata()?);
        stamp = format!("{{\"device\":{device},{}", &stamp[1..]);
    }
    let mut key = blake3::Hasher::new();
    for part in [version.as_bytes(), abs.as_os_str().as_encoded_bytes(), stamp.as_bytes(), settings.as_bytes()] {
        key.update(&(part.len() as u64).to_le_bytes());
        key.update(part);
    }
    Ok(project.join(".plastic/tracking").join(format!("{kind}-v1-{}.json", key.finalize().to_hex())))
}

/// Reads a cached track. A track saved under the key from before stamps dropped the device number
/// still loads, and is copied to the current key so it survives the next volume renumber.
fn read_tracked<T: Serialize + DeserializeOwned>(
    project: &Path, source: &Path, kind: &str, version: &str, settings: &str,
) -> Result<T> {
    let path = cache_path(project, source, kind, version, settings)?;
    read_cache(&path).or_else(|error| {
        let legacy: T = read_cache(&cache_path_with(project, source, kind, version, settings, true)?).map_err(|_| error)?;
        let _ = publish(project, &path, &legacy);
        Ok(legacy)
    })
}

fn read_cache<T: DeserializeOwned>(path: &Path) -> Result<T> {
    ensure!(path.symlink_metadata()?.is_file(), "not a regular cache file");
    serde_json::from_reader(BufReader::new(File::open(path)?)).context("read tracking cache")
}

fn publish(project: &Path, path: &Path, data: &impl Serialize) -> Result<()> {
    private_dir(&project.join(".plastic"), false)?;
    let dir = path.parent().context("tracking cache parent")?;
    private_dir(dir, false)?;
    let stage = Scratch::new(dir)?;
    let tmp = stage.0.join("entry.json");
    let mut out = BufWriter::new(File::create(&tmp)?);
    serde_json::to_writer(&mut out, data)?;
    out.flush()?;
    fs::rename(tmp, path).context("publish tracking cache")
}

fn seed_key(seed: &PointRef) -> String {
    format!("{} {} {} {}", seed.at.0, seed.x, seed.y, seed.size)
}

fn check_seed(seed: &PointRef) -> Result<()> {
    ensure!(seed.at >= Time::ZERO, "the pick time must not be negative");
    ensure!([seed.x, seed.y].iter().all(|v| (0.0..=1.0).contains(v)), "the point must be inside the frame: x and y from 0 to 1");
    ensure!(seed.size > 0.0 && seed.size <= 1.0, "the point size must be above 0 and at most 1");
    Ok(())
}

/// Tracks `seed` forward and back through `source`, or reads the cached path.
pub fn track_point(
    project: &Path, source: &Path, seed: PointRef, refresh: bool, cancel: &Cancel, progress: impl FnMut(usize, usize),
) -> Result<PointTrack> {
    check_seed(&seed)?;
    let path = cache_path(project, source, "point", POINT_TRACKS, &seed_key(&seed))?;
    if !refresh && let Ok(track) = read_tracked::<PointTrack>(project, source, "point", POINT_TRACKS, &seed_key(&seed))
        && track.valid()
    {
        return Ok(track);
    }
    let index = pts_index_cached(source)?;
    let bin = compile_helper("tracking", "point", POINT_HELPER, cancel)?;
    let mut command = Command::new(bin);
    command.arg(source).arg(seed.at.secs().to_string()).arg(seed.x.to_string()).arg(seed.y.to_string()).arg(seed.size.to_string());
    let frames = lines(&mut command, &index, cancel, progress)?;
    let track = PointTrack { index, frames };
    ensure!(track.valid(), "The point could not be tracked. Pick a spot with visible detail.");
    publish(project, &path, &track)?;
    Ok(track)
}

pub fn load_point(project: &Path, source: &Path, seed: &PointRef) -> Result<PointTrack> {
    let read = || -> Result<PointTrack> {
        let track: PointTrack = read_tracked(project, source, "point", POINT_TRACKS, &seed_key(seed))?;
        ensure!(track.valid(), "invalid point track");
        Ok(track)
    };
    read().with_context(|| format!(
        "No current track for the point {}, {} at {}s in {}. Run plastic track first.",
        seed.x, seed.y, seed.at.secs(), source.display()))
}

/// Detects faces on every frame of `source`, or reads the cached boxes.
pub fn track_faces(project: &Path, source: &Path, refresh: bool, cancel: &Cancel, progress: impl FnMut(usize, usize)) -> Result<Faces> {
    let path = cache_path(project, source, "faces", FACE_TRACKS, "")?;
    if !refresh && let Ok(faces) = read_tracked::<Faces>(project, source, "faces", FACE_TRACKS, "") && faces.valid() {
        return Ok(faces);
    }
    let index = pts_index_cached(source)?;
    let bin = compile_helper("tracking", "faces", FACE_HELPER, cancel)?;
    let frames = lines(Command::new(bin).arg(source), &index, cancel, progress)?;
    let mut faces = Faces { index, frames };
    ensure!(faces.valid(), "face detection returned invalid boxes");
    fill_gaps(&mut faces.frames);
    publish(project, &path, &faces)?;
    Ok(faces)
}

pub fn load_faces(project: &Path, source: &Path) -> Result<Faces> {
    let read = || -> Result<Faces> {
        let faces: Faces = read_tracked(project, source, "faces", FACE_TRACKS, "")?;
        ensure!(faces.valid(), "invalid face track");
        Ok(faces)
    };
    read().with_context(|| format!("No current face track for {}. Run plastic track --faces first.", source.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Stdio;

    /// A trim inside a frame, without re-encoding, leaves a sliver of the frame before it. The sliver can be
    /// nearly a whole frame or far less than a millisecond.
    #[cfg(target_os = "macos")]
    #[test]
    fn helpers_start_a_trimmed_clip_on_the_renderers_first_frame() {
        use crate::matte::{MatteMode, make_matte_with_mode};
        let dir = std::env::temp_dir().join(format!("plastic-leftover-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let ffmpeg = |args: &[&str]| assert!(std::process::Command::new("ffmpeg").current_dir(&dir).args(["-nostdin", "-v", "error", "-y"]).args(args).status().unwrap().success());
        ffmpeg(&["-f", "lavfi", "-i", "testsrc2=size=320x180:rate=30:duration=4", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-g", "60", "whole.mp4"]);
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let cancel = Cancel::new();
        for at in ["0", "0.7", "1.0335", "1.0664"] {
            ffmpeg(&["-ss", at, "-i", "whole.mp4", "-t", "2", "-c", "copy", "trim.mp4"]);
            let clip = dir.join("trim.mp4");
            let index = crate::probe::pts_index(&clip).unwrap();
            // `lines` compares every frame count and time with the renderer's.
            let faces: Vec<Vec<[f64; 4]>> = lines(std::process::Command::new(compile_helper("tracking", "faces", FACE_HELPER, &cancel).unwrap()).arg(&clip), &index, &cancel, |_, _| {})
                .map(|frames: Vec<FaceLine>| frames.into_iter().map(|f| f.faces).collect()).unwrap_or_else(|e| panic!("trim at {at}: {e:#}"));
            assert_eq!(faces.len(), index.len(), "trim at {at}");
            for (from, to, frames) in [(0.0, 0.2, 7), (0.5, 0.7, 7)] {
                let matte = make_matte_with_mode(&repo, &clip, from, to, &dir.join("m.mkv"), &cancel, MatteMode { fast: true, ..MatteMode::default() })
                    .unwrap_or_else(|e| panic!("trim at {at}, matte from {from}: {e:#}"));
                assert_eq!(matte.frames, frames);
                assert!((matte.first - index.time(index.nearest(plastic_core::time::Time::try_from_secs(from).unwrap())).secs()).abs() < 0.002, "trim at {at}: {}", matte.first);
            }
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_face_the_detector_misses_keeps_its_box_while_another_face_stays() {
        let (left, right) = ([0.1, 0.2, 0.3, 0.6], [0.6, 0.2, 0.8, 0.6]);
        let mut frames: Vec<FaceLine> = (0..12).map(|k| FaceLine { faces: if k == 0 { vec![left, right] } else { vec![left] } }).collect();
        fill_gaps(&mut frames);
        for (k, frame) in frames.iter().enumerate() {
            let expected = if k <= FACE_GAP { vec![left, right] } else { vec![left] };
            assert_eq!(frame.faces, expected, "frame {k}");
        }
    }

    #[test]
    fn a_seen_face_does_not_end_the_hold_of_a_face_that_overlaps_it() {
        let (front, behind) = ([0.3, 0.2, 0.5, 0.6], [0.45, 0.25, 0.65, 0.65]);
        let mut frames: Vec<FaceLine> = (0..4).map(|k| FaceLine { faces: if k == 0 { vec![front, behind] } else { vec![front] } }).collect();
        fill_gaps(&mut frames);
        for (k, frame) in frames.iter().enumerate() {
            assert_eq!(frame.faces, vec![front, behind], "frame {k}");
        }
    }

    /// A bright dot on a dark frame at x = 100 + 5k px (pixel edges), y = 180; hidden on `hidden` frames.
    fn dot_clip(path: &Path, hidden: std::ops::Range<u32>) {
        let mut ffmpeg = Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-y", "-f", "rawvideo", "-pixel_format", "gray",
            "-video_size", "640x360", "-framerate", "30", "-i", "-", "-pix_fmt", "yuv420p", "-c:v", "libx264", "-crf", "4"])
            .arg(path).stdin(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
        let mut input = ffmpeg.stdin.take().unwrap();
        for k in 0..60u32 {
            let cx = 100. + 5. * f64::from(k);
            let frame: Vec<u8> = (0..360 * 640).map(|i| {
                let (x, y) = (f64::from(i % 640) + 0.5, f64::from(i / 640) + 0.5);
                let cover = if hidden.contains(&k) { 0. } else { (8.5 - (x - cx).hypot(y - 180.)).clamp(0., 1.) };
                (40. + 195. * cover).round() as u8
            }).collect();
            input.write_all(&frame).unwrap();
        }
        drop(input);
        assert!(ffmpeg.wait().unwrap().success());
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn a_lost_point_reports_its_range_and_holds_the_last_position() {
        let dir = Scratch::new(&std::env::temp_dir()).unwrap();
        let clip = dir.0.join("dot.mp4");
        dot_clip(&clip, 40..45);
        let seed = PointRef { at: Time::ZERO, x: 100. / 640., y: 0.5, size: 0.06 };
        let track = track_point(&dir.0, &clip, seed, false, &Cancel::new(), |_, _| {}).unwrap();
        let px = |k: u32| track.at(Time::of_frame(u64::from(k), 30)).map(|v| v * 640.);
        assert!((px(10)[0] - 150.).abs() < 1., "{:?}", px(10));
        assert_eq!(track.lost(), [Lost { from: 40. / 30., to: 44. / 30. }]);
        assert_eq!(px(42), px(39));
        assert!((px(39)[0] - 295.).abs() < 1., "{:?}", px(39));
        let cached = load_point(&dir.0, &clip, &seed).unwrap();
        assert_eq!(cached.lost(), track.lost());
        assert!(load_point(&dir.0, &clip, &PointRef { x: 0.2, ..seed }).is_err());
        // A track saved before stamps dropped the device number still loads, and moves to the new key.
        let current = cache_path(&dir.0, &clip, "point", POINT_TRACKS, &seed_key(&seed)).unwrap();
        fs::rename(&current, cache_path_with(&dir.0, &clip, "point", POINT_TRACKS, &seed_key(&seed), true).unwrap()).unwrap();
        assert_eq!(load_point(&dir.0, &clip, &seed).unwrap().lost(), track.lost());
        assert!(current.is_file(), "the old track was not copied to the current key");
    }
}

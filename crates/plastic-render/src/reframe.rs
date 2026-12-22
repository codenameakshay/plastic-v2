//! Subject-following position keyframes for the full frame or a layout slot.
use std::{
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use anyhow::{Context, Result, bail};
use plastic_core::{
    layout::{Frame, Slot, clip_rect},
    model::{
        Content, Crop, KeyProp, Keyframe, KeyframeTrack, MediaKind, Project, TrackKind, Transform,
    },
    motion::source_time,
    time::Time,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Deserialize)]
struct Center {
    x: f64,
    y: f64,
}

#[derive(Serialize)]
struct Query {
    path: PathBuf,
    times: Vec<f64>,
}

#[derive(Debug, Serialize)]
pub struct TrackedClip {
    pub item: String,
    pub detections: usize,
}

struct Segment {
    window: Option<Slot>,
    active: bool,
    times: Vec<Time>,
}

struct Job {
    track: usize,
    item: usize,
    source: (u32, u32),
    segments: Vec<Segment>,
    query: Query,
}

/// Add position keyframes to eligible clips in the new canvas, without saving.
/// With a slot track, only follow its subject while it occupies a layout slot.
pub fn track_subjects(
    project: &mut Project,
    dir: &Path,
    repo: &Path,
    canvas: (u32, u32),
    slot_track: Option<&str>,
) -> Result<Vec<TrackedClip>> {
    if !cfg!(target_os = "macos") {
        bail!("subject tracking requires Apple Vision on macOS");
    }
    track_with(
        project,
        dir,
        canvas,
        slot_track,
        |seconds, samples| {
            eprintln!(
                "Tracking subjects over {seconds:.1} timeline seconds ({samples} samples); Apple Vision can take time on long footage"
            );
        },
        |jobs| detect(repo, jobs),
    )
}

fn track_with(
    project: &mut Project,
    dir: &Path,
    canvas: (u32, u32),
    slot_track: Option<&str>,
    announce: impl FnOnce(f64, usize),
    detector: impl FnOnce(&[Job]) -> Result<Vec<Vec<Option<Center>>>>,
) -> Result<Vec<TrackedClip>> {
    if canvas.0 == 0 || canvas.1 == 0 {
        bail!("subject tracking needs a nonempty canvas");
    }
    if let Some(id) = slot_track
        && !project
            .tracks
            .iter()
            .any(|t| t.id == id && t.visible && t.kind == TrackKind::Video)
    {
        bail!("no visible video track {id:?}");
    }
    let bottom = project
        .tracks
        .iter()
        .rposition(|t| t.kind == TrackKind::Video && t.visible);
    let mut boundaries = project
        .tracks
        .iter()
        .filter(|t| t.visible && t.kind == TrackKind::Layout)
        .flat_map(|t| &t.items)
        .filter(|i| !i.hidden && matches!(i.content, Content::LayoutSwitch { .. }))
        .flat_map(|i| [i.start, i.end])
        .collect::<Vec<_>>();
    boundaries.sort_unstable();
    boundaries.dedup();
    let mut jobs = Vec::new();
    let mut seconds = 0.0;
    for (ti, track) in project.tracks.iter().enumerate() {
        if track.kind != TrackKind::Video
            || !track.visible
            || track.locked
            || slot_track.is_some_and(|id| track.id != id)
        {
            continue;
        }
        for (ii, item) in track.items.iter().enumerate() {
            let Content::Video {
                media,
                src_in,
                speed,
                look,
                ..
            } = &item.content
            else {
                continue;
            };
            if item.hidden
                || item.start >= item.end
                || look.auto_reframe == Some(false)
                || look.crop != Crop::default()
                || look
                    .keyframes
                    .iter()
                    .any(|t| is_framing(t.property) && !t.keyframes.is_empty())
                || item.bound_matte().is_some()
            {
                continue;
            }
            let Some(MediaKind::Video {
                width,
                height,
                duration,
                ..
            }) = project.media.get(media).map(|m| &m.kind)
            else {
                continue;
            };
            if *width == 0 || *height == 0 || *duration <= Time::ZERO {
                continue;
            }
            let source = (*width, *height);
            let old_canvas = (project.canvas.width, project.canvas.height);
            if look.transform != Transform::default()
                && !(look.auto_reframe == Some(true)
                    && old_canvas.0 > 0
                    && old_canvas.1 > 0
                    && look.transform
                        == (Transform {
                            scale: centered_scale(old_canvas, source),
                            ..Transform::default()
                        }))
            {
                continue;
            }
            let cuts = boundaries.partition_point(|&t| t <= item.start);
            let mut edges = std::iter::once(item.start)
                .chain(
                    boundaries[cuts..]
                        .iter()
                        .copied()
                        .take_while(|&t| t < item.end),
                )
                .chain(std::iter::once(item.end))
                .collect::<Vec<_>>();
            // An unrelated layout switch must not interrupt smoothing.
            let slot = |time| Frame::at(project, time).slot(&track.id);
            let mut last = slot(item.start);
            edges.retain(|&time| {
                if time == item.start || time == item.end {
                    return true;
                }
                let next = slot(time);
                std::mem::replace(&mut last, next) != next
            });
            let mut segments = Vec::new();
            let mut times = Vec::new();
            for edge in edges.windows(2) {
                let (from, to) = (edge[0], edge[1]);
                let window = slot(from);
                let active = (window.is_some() || slot_track.is_none() && bottom == Some(ti))
                    && geometry(window, canvas, source).1.iter().any(|&m| m > 0.5);
                let count = if active {
                    ((to - from).secs() * 4.0).ceil().clamp(1.0, 1200.0) as i64
                } else {
                    1
                };
                let last = to - Time(1);
                let mut samples = (0..=count)
                    .map(|i| {
                        from + Time(
                            (((last - from).0 as i128) * i128::from(i) / i128::from(count)) as i64,
                        )
                    })
                    .collect::<Vec<_>>();
                samples.dedup();
                if active {
                    seconds += (to - from).secs();
                    // Avoid decoding at the exclusive end of the source.
                    let max_source = (*duration - Time::from_millis(1)).max(Time::ZERO);
                    times.extend(samples.iter().map(|&at| {
                        source_time(*speed, *src_in, item.start, item.end, at)
                            .clamp(Time::ZERO, max_source)
                            .secs()
                    }));
                }
                segments.push(Segment {
                    window,
                    active,
                    times: samples,
                });
            }
            if times.is_empty() {
                continue;
            }
            let path = project
                .media_path(dir, media)
                .context("missing subject tracking source")?;
            jobs.push(Job {
                track: ti,
                item: ii,
                source,
                segments,
                query: Query { path, times },
            });
        }
    }
    if jobs.is_empty() {
        return Ok(vec![]);
    }
    announce(seconds, jobs.iter().map(|job| job.query.times.len()).sum());
    let found = detector(&jobs)?;
    let mut tracked = Vec::new();
    for (job, centers) in jobs.into_iter().zip(found) {
        let detections = centers.iter().flatten().count();
        if detections == 0 {
            continue;
        }
        let item = &mut project.tracks[job.track].items[job.item];
        let Content::Video { look, .. } = &mut item.content else {
            unreachable!()
        };
        let mut values: [Vec<Keyframe>; 3] = Default::default();
        let mut consumed = 0;
        let design = f64::from(canvas.1) / 1080.0;
        for segment in job.segments {
            let (size, margins, cover) = geometry(segment.window, canvas, job.source);
            let scale = if segment.window.is_some() {
                1.0
            } else if slot_track.is_none() && bottom == Some(job.track) {
                cover
            } else {
                1.0
            };
            let count = segment.times.len();
            let smooth = if segment.active {
                let raw = &centers[consumed..consumed + count];
                consumed += count;
                smooth_centers(raw)
            } else {
                vec![None; count]
            };
            for (at, point) in segment.times.into_iter().zip(smooth) {
                let [x, y] = point.map_or([0.0; 2], |c| {
                    let c = [c.x, c.y];
                    std::array::from_fn(|i| {
                        (((0.5 - c[i]) * size[i]).clamp(-margins[i], margins[i]) / design) as f32
                    })
                });
                for (keys, value) in values.iter_mut().zip([x, y, scale as f32]) {
                    keys.push(Keyframe {
                        time: at - item.start,
                        value,
                        ease: None,
                    });
                }
            }
        }
        look.transform.x = values[0][0].value;
        look.transform.y = values[1][0].value;
        look.transform.scale = values[2][0].value;
        look.keyframes.retain(|k| !is_framing(k.property));
        for (property, keyframes) in [KeyProp::X, KeyProp::Y, KeyProp::Scale]
            .into_iter()
            .zip(values)
        {
            if property != KeyProp::Scale || keyframes.iter().any(|k| k.value != keyframes[0].value)
            {
                look.keyframes.push(KeyframeTrack {
                    property,
                    keyframes,
                    ease_in_out: true,
                    repeat: None,
                });
            }
        }
        look.auto_reframe = Some(true);
        tracked.push(TrackedClip {
            item: item.id.clone(),
            detections,
        });
    }
    Ok(tracked)
}

fn is_framing(property: KeyProp) -> bool {
    matches!(
        property,
        KeyProp::X | KeyProp::Y | KeyProp::Scale | KeyProp::Rotation
    )
}

fn centered_scale(canvas: (u32, u32), source: (u32, u32)) -> f32 {
    (f64::from(source.0) * f64::from(canvas.1)
        / (f64::from(source.1) * f64::from(canvas.0)))
    .max(1.0) as f32
}

fn geometry(
    slot: Option<Slot>,
    canvas: (u32, u32),
    source: (u32, u32),
) -> ([f64; 2], [f64; 2], f64) {
    let [l, t, r, b] = clip_rect(slot.unwrap_or(Slot([0.0, 0.0, 1.0, 1.0])), None, canvas);
    let (sw, sh) = (f64::from(source.0), f64::from(source.1));
    let cover = ((r - l) / sw).max((b - t) / sh);
    let contain = (f64::from(canvas.0) / sw).min(f64::from(canvas.1) / sh);
    let size = [sw * cover, sh * cover];
    (
        size,
        [
            ((size[0] - (r - l)) * 0.5).max(0.0),
            ((size[1] - (b - t)) * 0.5).max(0.0),
        ],
        cover / contain,
    )
}

fn smooth_centers(raw: &[Option<Center>]) -> Vec<Option<Center>> {
    let detected = raw
        .iter()
        .enumerate()
        .filter_map(|(i, v)| v.map(|v| (i, v)))
        .collect::<Vec<_>>();
    let mut cursor = 0;
    let mix = |a: Center, b: Center, t: f64| Center {
        x: a.x + (b.x - a.x) * t,
        y: a.y + (b.y - a.y) * t,
    };
    let filled = (0..raw.len())
        .map(|i| {
            while cursor < detected.len() && detected[cursor].0 < i {
                cursor += 1;
            }
            let before = cursor.checked_sub(1).map(|j| detected[j]);
            let after = detected.get(cursor).copied();
            match (before, after) {
                (Some((a, p)), Some((b, q))) => Some(mix(p, q, (i - a) as f64 / (b - a) as f64)),
                (Some((_, v)), None) | (None, Some((_, v))) => Some(v),
                (None, None) => None,
            }
        })
        .collect::<Vec<_>>();
    filled
        .iter()
        .enumerate()
        .map(|(i, point)| {
            let point = (*point)?;
            let left = filled[i.saturating_sub(1)]?;
            let right = filled[(i + 1).min(filled.len() - 1)]?;
            // Limit drift from a detection. A mean alone can lose a
            // subject during a jump or at the edge of a narrow crop.
            Some(mix(point, mix(left, right, 0.5), 0.25))
        })
        .collect()
}

fn detect(repo: &Path, jobs: &[Job]) -> Result<Vec<Vec<Option<Center>>>> {
    let mut child = Command::new("swift")
        .args(["-O", "-suppress-warnings"])
        .arg(repo.join("tools/matte/track.swift"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("run the Apple Vision subject detector (install Xcode command line tools)")?;
    let mut input = child.stdin.take().context("subject detector stdin")?;
    let request = serde_json::to_vec(&jobs.iter().map(|job| &job.query).collect::<Vec<_>>())?;
    let sent = input.write_all(&request);
    drop(input);
    let result = child
        .wait_with_output()
        .context("wait for the subject detector")?;
    if !result.status.success() {
        bail!(
            "Apple Vision subject detector: {}",
            String::from_utf8_lossy(&result.stderr).trim()
        );
    }
    sent.context("send subject detector queries")?;
    let found: Vec<Vec<Option<Center>>> =
        serde_json::from_slice(&result.stdout).context("read subject detections")?;
    if found.len() != jobs.len()
        || found.iter().zip(jobs).any(|(row, job)| {
            row.len() != job.query.times.len()
                || row
                    .iter()
                    .flatten()
                    .any(|c| !(0.0..=1.0).contains(&c.x) || !(0.0..=1.0).contains(&c.y))
        })
    {
        bail!("subject detector returned invalid samples");
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::Frames;
    use plastic_core::{
        layout,
        model::{Canvas, Media},
        motion::animate,
        tsx,
    };
    use std::{collections::BTreeMap, sync::Arc};

    const CANVAS: (u32, u32) = (1080, 1920);
    const PAN: &str =
        r#"<track id="camera" kind="video"><clip id="cam" src="pan" start={0} end={2} /></track>"#;
    const PIP: &str = r#"<track id="layout" kind="layout"><adjustment id="pip" start={0} end={2}
        adjustmentKind="layout" layoutPresetId="pip-bottom-right" layoutSlots={[{slotIndex:1,trackId:"camera"}]} /></track>"#;

    fn project(pip: bool, path: &Path) -> Project {
        let mut p = Project {
            id: "test".into(),
            name: "Follow subject".into(),
            canvas: Canvas {
                width: CANVAS.0,
                height: CANVAS.1,
                fps: 24,
                sample_rate: 48_000,
            },
            media: BTreeMap::from([(
                "pan".into(),
                Media {
                    name: "pan.mp4".into(),
                    path: path.to_path_buf(),
                    kind: MediaKind::Video {
                        width: 640,
                        height: 360,
                        has_audio: false,
                        duration: Time::from_millis(2000),
                    },
                },
            )]),
            tracks: vec![],
            markers: vec![],
            provenance: None,
        };
        let src = format!("<timeline>{}{PAN}</timeline>", if pip { PIP } else { "" });
        p = tsx::apply(None, &p, src, Path::new("."), true)
            .unwrap()
            .project;
        p
    }

    fn projection(p: &Project, k: u64, subject: [f64; 2]) -> ([f64; 2], [f64; 4]) {
        let (ti, ii) = plastic_core::ops::find(p, "cam").unwrap();
        let item = &p.tracks[ti].items[ii];
        let Content::Video { look, .. } = &item.content else {
            unreachable!()
        };
        let at = Time::of_frame(k, p.canvas.fps);
        let a = animate(look, at - item.start);
        let mut t = Transform {
            x: a.x,
            y: a.y,
            scale: a.scale,
            ..Transform::default()
        };
        let design = f64::from(CANVAS.1) / 1080.0;
        let slot = Frame::at(p, at).slot("camera");
        if let Some(slot) = slot {
            layout::cover(&mut t, slot, CANVAS, (640, 360), design);
        }
        let contain = (f64::from(CANVAS.0) / 640.0).min(f64::from(CANVAS.1) / 360.0);
        let scale = contain * f64::from(t.scale);
        (
            [
                f64::from(CANVAS.0) * 0.5 + f64::from(t.x) * design + (subject[0] - 320.0) * scale,
                f64::from(CANVAS.1) * 0.5 + f64::from(t.y) * design + (subject[1] - 180.0) * scale,
            ],
            clip_rect(slot.unwrap_or(Slot([0., 0., 1., 1.])), None, CANVAS),
        )
    }

    fn roundtrip(p: &Project) -> Project {
        let printed = tsx::print(p, "test");
        assert!(printed.contains("keyframeTracks="));
        let reopened = Project::from_bytes(
            &serde_json::to_vec(&plastic_core::model::ProjectFile::new(p.clone()))
            .unwrap(),
        )
        .unwrap();
        assert_eq!(
            tsx::apply(None, &reopened, printed, Path::new("."), true)
                .unwrap()
                .project,
            reopened
        );
        reopened
    }

    #[test]
    fn editable_keys_follow_subject_in_full_frame_and_pip() {
        for pip in [false, true] {
            let mut p = project(pip, Path::new("pan.mp4"));
            let summary = track_with(
                &mut p,
                Path::new("."),
                CANVAS,
                pip.then_some("camera"),
                |_, _| {},
                |jobs| {
                    Ok(jobs
                        .iter()
                        .map(|j| {
                            j.query
                                .times
                                .iter()
                                .map(|at| {
                                    // A moving subject and a short missed detection interval.
                                    (!(0.45..0.8).contains(at)).then_some(Center {
                                        x: (130.0 + at * 185.0) / 640.0,
                                        y: 0.44,
                                    })
                                })
                                .collect()
                        })
                        .collect())
                },
            )
            .unwrap();
            assert_eq!(
                summary.iter().map(|s| s.item.as_str()).collect::<Vec<_>>(),
                ["cam"]
            );
            let p = roundtrip(&p);
            for k in [0, 5, 12, 18, 31, 42, 47] {
                let ([x, _], [l, _, r, _]) =
                    projection(&p, k, [130.0 + k as f64 / 24.0 * 185.0, 158.0]);
                assert!(
                    (l + 0.30 * (r - l)..=r - 0.30 * (r - l)).contains(&x),
                    "frame {k}: {x} outside crop center {l}..{r}"
                );
            }
        }
    }

    #[test]
    fn announces_long_tracking_work_before_starting_detector() {
        use std::cell::Cell;
        let mut p = project(false, Path::new("pan.mp4"));
        let end = Time::from_millis(600_000);
        p.tracks[0].items[0].end = end;
        let MediaKind::Video { duration, .. } = &mut p.media.get_mut("pan").unwrap().kind else {
            panic!("missing video");
        };
        *duration = end;
        let announcement = Cell::new(None);
        let tracked = track_with(
            &mut p,
            Path::new("."),
            CANVAS,
            None,
            |seconds, samples| announcement.set(Some((seconds, samples))),
            |jobs| {
                assert_eq!(announcement.get(), Some((600.0, 1201)));
                assert_eq!(jobs[0].query.times.len(), 1201);
                Ok(vec![vec![None; 1201]])
            },
        )
        .unwrap();
        assert!(tracked.is_empty());
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "requires PLASTIC_TRACKING_FIXTURE: the labelled camera excerpt"]
    fn vision_keeps_labelled_fixture_subject_visible_after_reopen() {
        let path = PathBuf::from(
            std::env::var_os("PLASTIC_TRACKING_FIXTURE").expect("labelled fixture path"),
        );
        let root = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
        let labels = [
            // The fixture's pan overlay first appears at source frame 1.
            (1, 155.),
            (6, 195.),
            (12, 234.),
            (18, 275.),
            (24, 327.),
            (30, 367.),
            (36, 405.),
            (42, 445.),
        ];
        for pip in [false, true] {
            let mut p = project(pip, &path);
            let summary = track_subjects(
                &mut p,
                Path::new("."),
                root,
                CANVAS,
                pip.then_some("camera"),
            )
            .unwrap();
            assert_eq!(summary[0].item, "cam");
            assert!(summary[0].detections >= 6, "{summary:?}");
            let p = roundtrip(&p);
            let (w, h) = (270, 480);
            let mut frames = Frames::new(Arc::new(p.clone()), Path::new("."), w, h).unwrap();
            for (k, sx) in labels {
                let ([x, y], [l, t, r, b]) = projection(&p, k, [sx, 152.]);
                let inset = 0.17 * (r - l);
                assert!(
                    (l + inset..=r - inset).contains(&x) && (t..=b).contains(&y),
                    "PiP={pip}, frame {k}: ({x},{y}) outside {l}..{r}, {t}..{b}"
                );
                let px = frames.render(k).unwrap();
                let (u, v) = ((x / 4.0) as usize, (y / 4.0) as usize);
                let [red, green, blue, _] = px[(v * w as usize + u) * 4..][..4] else {
                    unreachable!()
                };
                assert!(
                    red > 75 && red > green && green >= blue,
                    "PiP={pip}, frame {k}: expected the face near ({u},{v}), got {red},{green},{blue}"
                );
            }
        }
    }
}

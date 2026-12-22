use plastic_core::fx::{Interpolation, Keys};
use plastic_core::model::{Content, Item, Keyframe, Look, Media, MediaKind, Project, Speed, Track, TrackKind, Transition};
use plastic_core::time::Time;
use plastic_media::cancel::Cancel;
use plastic_render::export::{Frames, prerender_retime};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Scratch {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("plastic-retime-{name}-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(dir.join("p.plastic")).unwrap();
        Scratch(dir)
    }

    fn project(&self) -> PathBuf {
        self.0.join("p.plastic")
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A lossless clip drawn by an ffmpeg filter graph.
fn encode(path: &Path, graph: &str, extra: &[&str]) {
    let out = Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-y", "-f", "lavfi", "-i", graph])
        .args(extra)
        .args(["-c:v", "libx264", "-qp", "0", "-g", "30", "-bf", "0", "-pix_fmt", "yuv420p"])
        .arg(path)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
}

fn project(source: &Path, (width, height): (u32, u32), fps: u32, items: Vec<Item>) -> Project {
    let mut p: Project = serde_json::from_value(serde_json::json!({
        "id": "p", "name": "P", "media": {}, "tracks": [],
        "canvas": {"width": width, "height": height, "fps": fps, "sample_rate": 48000}
    })).unwrap();
    p.media.insert("m".into(), Media {
        name: "m".into(),
        path: source.to_path_buf(),
        kind: MediaKind::Video { width, height, duration: Time::from_millis(3000), has_audio: false },
    });
    p.tracks.push(Track {
        id: "v".into(), name: "v".into(), kind: TrackKind::Video, visible: true, muted: false, locked: false, solo: false,
        unsupported: Default::default(), items,
    });
    p
}

fn clip(id: &str, start_ms: i64, end_ms: i64, src_in_ms: i64, speed: Speed, look: Look) -> Item {
    Item {
        id: id.into(), name: id.into(), start: Time::from_millis(start_ms), end: Time::from_millis(end_ms),
        content: Content::Video { media: "m".into(), src_in: Time::from_millis(src_in_ms), audio: None, audio_source: None, look, speed },
        hidden: false, z_index: 0.0, unsupported: Default::default(),
    }
}

fn frames(p: &Project, dir: &Path) -> Frames {
    Frames::new(Arc::new(p.clone()), dir, p.canvas.width, p.canvas.height).unwrap()
}

/// Red of the canvas centre pixel.
fn centre_red(rgba: &[u8], width: u32, height: u32) -> u8 {
    rgba[((height / 2 * width + width / 2) * 4) as usize]
}

/// Bright-pixel weighted x centroid and the count of half-intensity pixels.
fn square(rgba: &[u8], width: u32) -> (f64, usize) {
    let (mut sum, mut weight, mut half) = (0.0, 0.0, 0);
    for (n, px) in rgba.as_chunks::<4>().0.iter().enumerate() {
        let v = f64::from(px[0]);
        if v > 200.0 {
            sum += ((n as u32 % width) as f64 + 0.5) * v;
            weight += v;
        } else if v > 60.0 {
            half += 1;
        }
    }
    (sum / weight, half)
}

fn ms(t: i64) -> Time {
    Time::from_millis(t)
}

#[test]
fn frame_blend_mixes_the_two_source_frames_and_nearest_picks_one() {
    let dir = Scratch::new("blend");
    let source = dir.0.join("ramp.mp4");
    encode(&source, "color=c=black:s=64x36:r=30:d=1,format=yuv420p,geq=lum='16+4*N':cb=128:cr=128", &[]);
    let speed = |interpolation| Speed { rate: 0.5, interpolation, ..Speed::default() };
    let blend = project(&source, (64, 36), 30, vec![clip("c", 0, 1000, 0, speed(Interpolation::Blend), Look::default())]);
    let nearest = project(&source, (64, 36), 30, vec![clip("c", 0, 1000, 0, speed(Interpolation::Nearest), Look::default())]);
    let (mut blend, mut nearest) = (frames(&blend, &dir.project()), frames(&nearest, &dir.project()));
    // Output frame 2k shows source frame k; frame 21 is half way between source frames 10 and 11.
    let frame_10 = centre_red(blend.render(20).unwrap(), 64, 36);
    let frame_11 = centre_red(blend.render(22).unwrap(), 64, 36);
    let mid = centre_red(blend.render(21).unwrap(), 64, 36);
    assert_eq!((frame_10, frame_11), (47, 51));
    assert!((f64::from(mid) - 49.0).abs() <= 1.0, "blend {mid}");
    assert_eq!(centre_red(nearest.render(21).unwrap(), 64, 36), 51, "ties go to the later frame");
}

#[test]
fn speed_ramp_and_freeze_show_the_expected_source_frames() {
    let dir = Scratch::new("ramp");
    let source = dir.0.join("numbered.mp4");
    encode(&source, "color=c=black:s=64x36:r=60:d=1,format=yuv420p,geq=lum='16+3*N':cb=128:cr=128", &[]);
    let red = |frame: u32| (f64::from(3 * frame) * 255.0 / 219.0).round() as u8;
    let keys = [Keyframe { time: Time::ZERO, value: 1.0, ease: None }, Keyframe { time: ms(1000), value: 0.0, ease: None }];
    let mut speed = Speed { ramp: Some(Keys::new(&keys).unwrap()), ..Speed::default() };
    speed.settle(Time::ZERO, ms(1000));
    let ramp = project(&source, (64, 36), 60, vec![clip("c", 0, 1000, 0, speed, Look::default())]);
    // S(0.5 s) = 0.375 s = source frame 22.5, so the later frame 23 shows.
    assert_eq!(centre_red(frames(&ramp, &dir.project()).render(30).unwrap(), 64, 36), red(23));

    let mut frozen = project(&source, (64, 36), 60, vec![clip("c", 0, 1000, 0, Speed::default(), Look::default())]);
    plastic_core::ops::apply(&mut frozen, &plastic_core::ops::Op::Freeze { item: "c".into(), at: ms(250), hold: ms(250) }).unwrap();
    let mut frozen = frames(&frozen, &dir.project());
    for k in 15..=30 {
        assert_eq!(centre_red(frozen.render(k).unwrap(), 64, 36), red(15), "frame {k} of the hold");
    }
    assert_eq!(centre_red(frozen.render(31).unwrap(), 64, 36), red(16), "play resumes after the hold");
}

#[test]
fn splits_at_the_edges_and_middle_of_a_freeze_render_the_unsplit_frames() {
    let dir = Scratch::new("hold-split");
    let source = dir.0.join("numbered.mp4");
    encode(&source, "color=c=black:s=64x36:r=60:d=1,format=yuv420p,geq=lum='16+3*N':cb=128:cr=128", &[]);
    let mut whole = project(&source, (64, 36), 60, vec![clip("c", 0, 1000, 0, Speed::default(), Look::default())]);
    plastic_core::ops::apply(&mut whole, &plastic_core::ops::Op::Freeze { item: "c".into(), at: ms(250), hold: ms(250) }).unwrap();
    let mut split = whole.clone();
    for at in [500, 375, 250] {
        plastic_core::ops::apply(&mut split, &plastic_core::ops::Op::Split { item: "c".into(), at: ms(at) }).unwrap();
    }
    assert_eq!(split.tracks[0].items.len(), 4);
    assert_eq!(split.problems(), Vec::<String>::new());
    let (mut whole_frames, mut split_frames) = (frames(&whole, &dir.project()), frames(&split, &dir.project()));
    for k in 0..60 {
        assert_eq!(centre_red(split_frames.render(k).unwrap(), 64, 36), centre_red(whole_frames.render(k).unwrap(), 64, 36), "frame {k}");
    }
    let out = dir.0.join("cut.xml");
    let report = plastic_render::export::export_timeline(&split, &dir.project(), &out, plastic_render::export::TimelineFormat::Premiere, 60, false).unwrap();
    assert!(report.warnings.contains(&"c~4: freeze frame exported as normal-speed video from its held frame".to_string()), "{:?}", report.warnings);
}

#[test]
fn optical_flow_places_the_square_between_source_frames_without_a_ghost() {
    let dir = Scratch::new("flow");
    let source = dir.0.join("square.mp4");
    let graph = "color=c=black:s=320x180:r=30:d=1[b];color=c=white:s=40x40:r=30:d=1[s];[b][s]overlay=x='40+8*n':y=70:eval=frame,format=yuv420p";
    encode(&source, graph, &[]);
    let speed = Speed { rate: 0.25, interpolation: Interpolation::Flow, ..Speed::default() };
    let p = project(&source, (320, 180), 30, vec![clip("c", 0, 1000, 0, speed, Look::default())]);
    let mut viewer = frames(&p, &dir.project());
    let (_, ghost) = square(viewer.render(2).unwrap(), 320);
    assert!(ghost >= 600, "the viewer shows the two-square blend until flow frames exist ({ghost})");

    let cancel = Cancel::new();
    let mut f = frames(&p, &dir.project());
    assert_eq!(prerender_retime(&f, 0..30, &cancel).unwrap(), 1);
    assert_eq!(prerender_retime(&f, 0..30, &cancel).unwrap(), 0, "cached");
    let (first, _) = square(f.render(0).unwrap(), 320);
    for m in 0..3 {
        let (base, _) = square(f.render(4 * m).unwrap(), 320);
        assert!((base - first - 8.0 * m as f64).abs() <= 0.5, "source frame {m} at {base}");
        for (step, offset) in [(1, 2.0), (2, 4.0), (3, 6.0)] {
            let (x, half) = square(f.render(4 * m + step).unwrap(), 320);
            assert!((x - base - offset).abs() <= 1.0, "frame {} centroid {x}, expected {}", 4 * m + step, base + offset);
            assert!(half < 200, "frame {} has {half} half-intensity pixels", 4 * m + step);
        }
    }

    // A changed source never matches the old intermediate.
    encode(&source, graph, &["-metadata", "title=changed"]);
    let f = frames(&p, &dir.project());
    assert_eq!(prerender_retime(&f, 0..30, &cancel).unwrap(), 1, "stale flow frames are rebuilt");
}

fn morph_project(source: &Path, prev_media: &str, prev_out: Option<Transition>) -> Project {
    let outgoing = Look { transition_out: prev_out, ..Look::default() };
    let morph = Transition { preset: "morph-cut".into(), duration: Some(ms(400)), direction: None, easing: None };
    let incoming = Look { transition_in: Some(morph), ..Look::default() };
    let mut p = project(source, (320, 180), 30, vec![
        clip("a", 0, 1000, 0, Speed::default(), outgoing),
        clip("b", 1000, 2000, 2000, Speed::default(), incoming),
    ]);
    if let Content::Video { media, .. } = &mut p.tracks[0].items[0].content {
        *media = prev_media.into();
    }
    p.media.insert("other".into(), p.media["m"].clone());
    p
}

#[test]
fn morph_cut_moves_the_square_across_the_jump_and_refuses_bad_cuts() {
    let dir = Scratch::new("morph");
    let source = dir.0.join("jump.mp4");
    encode(&source, "color=c=black:s=320x180:r=30:d=3[b];color=c=white:s=40x40:r=30:d=3[s];[b][s]overlay=x='if(lt(t,1.5),80,120)':y=70:eval=frame,format=yuv420p", &[]);
    let p = morph_project(&source, "m", None);
    let cancel = Cancel::new();
    let mut f = frames(&p, &dir.project());
    assert_eq!(prerender_retime(&f, 0..60, &cancel).unwrap(), 1);
    let (x, _) = square(f.render(29).unwrap(), 320);
    assert!((x - 100.0).abs() <= 0.5, "the outgoing clip is untouched ({x})");
    for k in [35, 36] {
        let (x, half) = square(f.render(k).unwrap(), 320);
        assert!((x - 120.0).abs() <= 2.0, "mid-window frame {k} centroid {x}");
        assert!(half < 200, "frame {k} has {half} half-intensity pixels");
    }
    assert!((square(f.render(42).unwrap(), 320).0 - 140.0).abs() <= 0.5, "play resumes after the window");

    let other = morph_project(&source, "other", None);
    let error = prerender_retime(&frames(&other, &dir.project()), 0..60, &cancel).unwrap_err().to_string();
    assert!(error.contains("same source"), "{error}");
    let dissolve = Transition { preset: "dissolve".into(), duration: Some(ms(400)), direction: None, easing: None };
    let crossed = morph_project(&source, "m", Some(dissolve));
    let error = prerender_retime(&frames(&crossed, &dir.project()), 0..60, &cancel).unwrap_err().to_string();
    assert!(error.contains("transitionOut"), "{error}");
}

/// Sum of red differences between neighbouring rows inside the moving box.
fn combing(rgba: &[u8], width: u32, rows: std::ops::Range<u32>) -> u64 {
    rows.map(|y| (0..width).map(|x| {
        let at = |y: u32| i64::from(rgba[((y * width + x) * 4) as usize]);
        at(y).abs_diff(at(y + 1))
    }).sum::<u64>()).sum()
}

#[test]
fn interlaced_source_renders_through_its_deinterlaced_conform() {
    let dir = Scratch::new("interlace");
    let source = dir.0.join("interlaced.mp4");
    let graph = "color=c=black:s=320x180:r=50:d=1[b];color=c=white:s=60x100:r=50:d=1[s];\
        [b][s]overlay=x='20+12*n':y=40:eval=frame,format=yuv420p,tinterlace=mode=interleave_top,setfield=tff";
    encode(&source, graph, &["-flags", "+ilme+ildct"]);
    assert!(plastic_media::proxy::interlaced(&source).unwrap());
    let p = project(&source, (320, 180), 25, vec![clip("c", 0, 1000, 0, Speed::default(), Look::default())]);
    let before = combing(frames(&p, &dir.project()).render(10).unwrap(), 320, 44..136);
    let conform = plastic_media::proxy::build_conform(&p, &dir.project(), "m", false).unwrap();
    assert_eq!(conform, plastic_media::proxy::conform_path(&p, &dir.project(), "m"));
    let after = combing(frames(&p, &dir.project()).render(10).unwrap(), 320, 44..136);
    assert!(before > 0 && after * 5 <= before, "combing {before} -> {after}");
}

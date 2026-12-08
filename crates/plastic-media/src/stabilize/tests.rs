use super::*;
use plastic_core::time::Time;

fn fixture_path() -> Analysis {
    let pts: Vec<_> = (0..120).map(|i| i + i / 30).collect();
    let frames = (0..pts.len()).map(|i| {
        let t = i as f64;
        let pose = Pose {
            x: 0.5 * t + (t * 1.7).sin() * 8.,
            y: (t * 1.1).cos() * 5.,
            angle: (t * 1.3).sin() * 0.018,
            log_scale: (t * 0.9).sin() * 0.01,
        };
        Observation { pose, tracked: i != 42, band_delta: None, homography: None, fallback: false }
    }).collect();
    Analysis { width: 1920, height: 1080, index: PtsIndex { time_base: (1, 30), pts, keyframes: vec![0] }, frames }
}

#[test]
fn report_windows_break_down_similarity_and_keep_nonuniform_warp() {
    let mut raw = fixture_path();
    for frame in &mut raw.frames[30..41] {
        frame.band_delta = Some([0.6, 0.8]);
    }
    let settings = Stabilize::default();
    let window = raw.index.time(30).secs()..raw.index.time(41).secs();
    let full = raw.prepare(settings).unwrap();
    let local = raw.prepare_in_range(settings, window.clone()).unwrap();
    assert_eq!(local.uv_at(raw.index.time(35)), full.uv_at(raw.index.time(35)));
    let r = local.report();
    assert_eq!(r.motion_window.tracked_frames, 11);
    assert_eq!(r.motion_window.from, window.start);
    assert!(r.before.x_px_rms > 1. && r.before.y_px_rms > 1.);
    assert!(r.before.degrees_rms > 0.1 && r.before.scale_percent_rms > 0.1);
    assert!(r.after.x_px_rms < 1e-8 && r.after.y_px_rms < 1e-8);
    assert!(r.after.degrees_rms < 1e-8 && r.after.scale_percent_rms < 1e-8);
    assert_eq!(r.band_warp.frame_pairs, 10);
    assert_eq!(r.band_warp.before_px_rms, Some(1.));
    assert_eq!(r.band_warp.after_px_rms, Some(1.));
    assert!(raw.prepare_in_range(settings, 47.0..48.0).is_err());
    assert!(raw.prepare_in_range(settings, 0.0..raw.index.time(29).secs())
        .unwrap().report().band_warp.before_px_rms.is_none());
}

fn sample(uv: [[f32; 3]; 2], x: f32, y: f32) -> [f32; 2] {
    uv.map(|[a, b, c]| a * x + b * y + c)
}

#[test]
fn stabilization_modes_limit_zoom_without_exposing_edges() {
    let raw = fixture_path();
    let lock = raw.prepare(Stabilize::default()).unwrap();
    let smooth = raw.prepare(Stabilize { mode: StabilizeMode::Smooth, ..Default::default() }).unwrap();
    let capped = raw.prepare(Stabilize { max_zoom: 1.01, ..Default::default() }).unwrap();
    let disabled = raw.prepare(Stabilize { strength: 0., ..Default::default() }).unwrap();
    assert!(lock.report().before.px_rms > 5. && lock.report().after.px_rms < 0.05);
    assert!(lock.report().after.degrees_rms < 0.001);
    assert!(smooth.report().after.px_rms < smooth.report().before.px_rms * 0.2);
    let residual = |prepared: &Prepared, i: usize| {
        let source_center = sample(prepared.uv_at(raw.index.time(i)), 0.5, 0.5)[0];
        raw.frames[i].pose.x - f64::from(source_center - 0.5) * f64::from(raw.width)
    };
    assert!(residual(&smooth, 110) - residual(&smooth, 10) > 40.);
    assert!(capped.report().after.px_rms > 0.5 && capped.report().coverage_limited_frames > 0);
    assert_eq!(lock.report().tracking_failed_frames[0].frame, 42);
    assert_eq!(capped.report().zoom, f64::from(1.01f32));
    assert!(lock.report().zoom > 1. && lock.report().zoom <= 1.25);
    assert_eq!(disabled.report().zoom, 1.);
    let manual = raw.prepare(Stabilize { zoom: plastic_core::stabilize::StabilizeZoom::Manual, max_zoom: 1.5, ..Default::default() }).unwrap();
    assert_eq!(manual.report().zoom, 1.5);
    assert!(manual.report().zoom > lock.report().zoom);
    let still = raw.prepare(Stabilize { zoom: plastic_core::stabilize::StabilizeZoom::Manual, max_zoom: 1.5, strength: 0., ..Default::default() }).unwrap();
    assert_eq!(still.report().zoom, 1.5);
    let [[a, _, c], _] = still.uv_at(raw.index.time(10));
    assert!((a - 1. / 1.5).abs() < 1e-5 && (c - (0.5 - 0.5 / 1.5)).abs() < 1e-5, "manual zoom without correction still zooms: {a} {c}");
    for i in 0..raw.frames.len() {
        let at = raw.index.time(i);
        for prepared in [&lock, &smooth, &capped] {
            for x in [0., 1.] {
                for y in [0., 1.] {
                    assert!(sample(prepared.uv_at(at), x, y).iter().all(|n| (-1e-6..=1.000_001).contains(n)));
                }
            }
        }
        assert_eq!(disabled.uv_at(at), [[1., 0., 0.], [0., 1., 0.]]);
    }
    let left = raw.index.time(29);
    let right = raw.index.time(30);
    let middle = Time((left.0 + right.0) / 2);
    assert_eq!(lock.uv_at(middle - Time(1)), lock.uv_at(left));
    assert_eq!(lock.uv_at(middle + Time(1)), lock.uv_at(right));
}

#[test]
fn cancelled_worker_is_reaped_without_waiting_for_an_output_line() {
    let raw = fixture_path();
    let cancel = Cancel::new();
    let start = std::time::Instant::now();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            std::thread::sleep(Duration::from_millis(80));
            cancel.cancel();
        });
        let error = samples(Command::new("/bin/sleep").arg("5"), &raw.index, &cancel, |_, _| {}).unwrap_err();
        assert!(crate::cancel::is_cancelled(&error));
    });
    assert!(start.elapsed() < Duration::from_secs(3));
}

#[test]
fn a_stamp_saved_before_the_volume_was_renumbered_is_still_current() {
    // macOS can give an APFS volume a new device number across a reboot. A stamp that differs only
    // in `device`, saved by older builds, must still match the unchanged file.
    let scratch = Scratch::new(&std::env::temp_dir()).unwrap();
    let source = scratch.0.join("camera.mov");
    let cancel = Cancel::new();
    fs::write(&source, "camera file bytes").unwrap();
    private_dir(&scratch.0.join(".plastic"), false).unwrap();
    let cache = Cache::new(&scratch.0, &source).unwrap();
    private_dir(&cache.root, false).unwrap();
    publish_json(&cache.data(&content_key(&source, &cancel).unwrap()), &fixture_path()).unwrap();
    analyze(&scratch.0, &source, false, &cancel, |_, _| panic!("cache miss")).unwrap();
    let mut locator: serde_json::Value = serde_json::from_slice(&fs::read(&cache.locator).unwrap()).unwrap();
    let device = std::os::unix::fs::MetadataExt::dev(&fs::metadata(&source).unwrap());
    locator["stamp"]["device"] = (device + 2).into();
    fs::write(&cache.locator, serde_json::to_vec(&locator).unwrap()).unwrap();
    assert_eq!(status(&scratch.0, &source), Status::Current);
    assert!(load(&scratch.0, &source).is_ok());
    locator["stamp"]["len"] = 1.into();
    fs::write(&cache.locator, serde_json::to_vec(&locator).unwrap()).unwrap();
    assert_eq!(status(&scratch.0, &source), Status::Stale, "a real change still makes the stamp stale");
}

#[test]
fn cache_reuses_same_bytes_at_another_path_and_rejects_an_edit() {
    let scratch = Scratch::new(&std::env::temp_dir()).unwrap();
    let source = scratch.0.join("source.mov");
    let copy = scratch.0.join("copy.mov");
    let cancel = Cancel::new();
    fs::write(&source, "source file bytes").unwrap();
    fs::copy(&source, &copy).unwrap();
    private_dir(&scratch.0.join(".plastic"), false).unwrap();
    let cache = Cache::new(&scratch.0, &source).unwrap();
    private_dir(&cache.root, false).unwrap();
    let key = content_key(&source, &cancel).unwrap();
    publish_json(&cache.data(&key), &fixture_path()).unwrap();
    let one = analyze(&scratch.0, &source, false, &cancel, |_, _| panic!("cache miss")).unwrap();
    let two = analyze(&scratch.0, &copy, false, &cancel, |_, _| panic!("cache miss")).unwrap();
    assert_eq!(one.index, two.index);
    assert_eq!(Cache::new(&scratch.0, &copy).unwrap().locate(&copy).unwrap(), cache.data(&key));
    assert!(load(&scratch.0, &copy).is_ok());
    assert_eq!(status(&scratch.0, &copy), Status::Current);
    assert_eq!(status(&scratch.0, &scratch.0.join("never.mov")), Status::Missing);
    fs::write(&copy, "changed media content").unwrap();
    assert!(load(&scratch.0, &copy).is_err());
    assert_eq!(status(&scratch.0, &copy), Status::Stale);
    assert!(load(&scratch.0, &source).is_ok());
}

#[test]
#[cfg(target_os = "macos")]
fn tracked_background_locks_despite_a_moving_masked_subject() {
    const W: usize = 320;
    const H: usize = 192;
    const N: usize = 54;
    let dir = Scratch::new(&std::env::temp_dir()).unwrap();
    let path = dir.0.join("shaken.mp4");
    let mask_path = dir.0.join("subject.gray");
    let mut mask_file = BufWriter::new(File::create(&mask_path).unwrap());
    let mut ffmpeg = Worker(Command::new("ffmpeg").args([
        "-nostdin", "-v", "error", "-f", "rawvideo", "-pixel_format", "gray", "-video_size", "320x192",
        "-framerate", "30", "-i", "-", "-pix_fmt", "yuv420p", "-c:v", "libx264", "-crf", "8",
    ]).arg(&path).stdin(Stdio::piped()).spawn().unwrap());
    let mut video = ffmpeg.0.stdin.take().unwrap();
    let mut poses = Vec::new();
    for i in 0..N {
        let t = i as f64;
        let pose = Pose {
            x: 7. * (t * 0.39).sin(), y: 4. * (t * 0.23).sin(),
            angle: 0.012 * (t * 0.27).sin(), log_scale: 0.007 * (t * 0.38).sin(),
        };
        poses.push(pose);
        let (s, c) = pose.angle.sin_cos();
        let z = (-pose.log_scale).exp();
        let subject_left = 90 + (31. * (t * 0.29).sin()) as i32;
        let mut luma = Vec::with_capacity(W * H);
        let mut mask = Vec::with_capacity(W * H);
        for y in 0..H as i32 {
            for x in 0..W as i32 {
                let (u, v) = (f64::from(x) - W as f64 / 2. - pose.x, f64::from(y) - H as f64 / 2. - pose.y);
                let (bx, by) = (z * (c * u + s * v), z * (-s * u + c * v));
                let background = 128. + 24. * (0.34 * bx + 0.10 * by).sin()
                    + 23. * (0.17 * bx - 0.27 * by).sin()
                    + 18. * (0.14 * by).sin() * (0.18 * bx).sin();
                let in_subject = |pad| (subject_left - pad..subject_left + 110 + pad).contains(&x)
                    && (51 - pad..156 + pad).contains(&y);
                let pattern = if ((x - subject_left) / 7 + y / 7) % 2 == 0 { 20 } else { 234 };
                luma.push(if in_subject(0) { pattern } else { background.round() as u8 });
                mask.push(if in_subject(12) { 255 } else { 0 });
            }
        }
        video.write_all(&luma).unwrap();
        mask_file.write_all(&mask).unwrap();
    }
    drop(video);
    mask_file.flush().unwrap();
    assert!(ffmpeg.0.wait().unwrap().success());
    let index = pts_index_cached(&path).unwrap();
    let cancel = Cancel::new();
    let exec = helper(&cancel).unwrap();
    let frames = samples(Command::new(exec).arg(&path).arg(&mask_path), &index, &cancel, |_, _| {}).unwrap();
    let analysis = Analysis { width: W as u32, height: H as u32, index, frames };
    let lock = analysis.prepare(Stabilize::default()).unwrap();
    assert!(lock.report().tracked_frames >= N - 2, "{:?}", lock.report());
    assert_eq!(lock.report().coverage_limited_frames, 0, "{:?}", lock.report());

    let (before, after): (Vec<_>, Vec<_>) = poses.iter().enumerate().map(|(i, p)| {
        let point = [p.x, p.y];
        let uv = lock.uv_at(analysis.index.time(i));
        let target = [p.x / W as f64 + 0.5, p.y / H as f64 + 0.5];
        let [[a, b, x], [c, d, y]] = uv.map(|row| row.map(f64::from));
        let det = a * d - b * c;
        let (x, y) = (target[0] - x, target[1] - y);
        let warped = [(d * x - b * y) / det * W as f64, (a * y - c * x) / det * H as f64];
        (point, warped)
    }).unzip();
    let rms = |path: &[[f64; 2]]| {
        let n = path.len() as f64;
        let mean = [path.iter().map(|p| p[0]).sum::<f64>() / n, path.iter().map(|p| p[1]).sum::<f64>() / n];
        (path.iter().map(|p| (p[0] - mean[0]).powi(2) + (p[1] - mean[1]).powi(2)).sum::<f64>() / n).sqrt()
    };
    assert!(rms(&before) > 4., "{}", rms(&before));
    assert!(rms(&after) < 0.5, "true residual: {}px; {:?}", rms(&after), lock.report());
}

type Mat3 = [[f64; 3]; 3];

fn project3(m: Mat3, [x, y]: [f64; 2]) -> [f64; 2] {
    let d = m[2][0] * x + m[2][1] * y + m[2][2];
    [(m[0][0] * x + m[0][1] * y + m[0][2]) / d, (m[1][0] * x + m[1][1] * y + m[1][2]) / d]
}

fn invert3(m: Mat3) -> Mat3 {
    let [[a, b, c], [d, e, f], [g, h, i]] = m;
    let (ca, cb, cc) = (e * i - f * h, f * g - d * i, d * h - e * g);
    let det = a * ca + b * cb + c * cc;
    [[ca / det, (c * h - b * i) / det, (b * f - c * e) / det],
     [cb / det, (a * i - c * g) / det, (c * d - a * f) / det],
     [cc / det, (b * g - a * h) / det, (a * e - b * d) / det]]
}

/// Encodes gray frames at 30 fps with libx264.
fn encode_gray(path: &Path, (w, h): (usize, usize), frames: impl Iterator<Item = Vec<u8>>) {
    let mut ffmpeg = Worker(Command::new("ffmpeg").args([
        "-nostdin", "-v", "error", "-f", "rawvideo", "-pixel_format", "gray", "-video_size", &format!("{w}x{h}"),
        "-framerate", "30", "-i", "-", "-pix_fmt", "yuv420p", "-c:v", "libx264", "-crf", "4",
    ]).arg(path).stdin(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap());
    let mut video = ffmpeg.0.stdin.take().unwrap();
    for frame in frames { video.write_all(&frame).unwrap(); }
    drop(video);
    assert!(ffmpeg.0.wait().unwrap().success());
}

/// Frame k shows the world pattern through `warp(k)`: frame-0 centred pixels to frame-k centred pixels.
fn wobbling_warp(k: usize) -> Mat3 {
    let t = k as f64;
    [[1. + 0.02 * (t * 0.21).sin(), 0.015 * (t * 0.17).sin(), 7. * (t * 0.23).sin()],
     [-0.012 * (t * 0.19).sin(), 1. + 0.016 * (t * 0.25).sin(), 5. * (t * 0.29).sin()],
     [9e-5 * (t * 0.27).sin(), 8e-5 * (t * 0.31).sin(), 1.]]
}

fn world_pattern([x, y]: [f64; 2]) -> f64 {
    128. + 26. * (0.31 * x + 0.11 * y).sin() + 24. * (0.19 * x - 0.29 * y + 1.3).sin()
        + 20. * (0.071 * x + 0.23 * y + 0.4).sin() * (0.13 * x - 0.053 * y).cos()
        + 16. * (0.43 * y + 0.6).sin() * (0.037 * x + 0.2).cos() + 12. * (0.57 * x - 0.09 * y).sin()
}

#[test]
#[cfg(target_os = "macos")]
fn perspective_model_holds_the_frame_corners_of_a_wobbling_warp() {
    const W: usize = 640;
    const H: usize = 360;
    const N: usize = 60;
    let dir = Scratch::new(&std::env::temp_dir()).unwrap();
    let path = dir.0.join("warp.mp4");
    encode_gray(&path, (W, H), (0..N).map(|k| {
        let inverse = invert3(wobbling_warp(k));
        let mut luma = Vec::with_capacity(W * H);
        for j in 0..H {
            for i in 0..W {
                let q = [i as f64 + 0.5 - W as f64 / 2., j as f64 + 0.5 - H as f64 / 2.];
                luma.push(world_pattern(project3(inverse, q)).round().clamp(0., 255.) as u8);
            }
        }
        luma
    }));
    let cancel = Cancel::new();
    let corner_errors = |model| {
        let analysis = analyze_model(&dir.0, &path, model, false, &cancel, |_, _| {}).unwrap();
        let settings = Stabilize { model, max_zoom: 2., ..Default::default() };
        let prepared = analysis.prepare(settings).unwrap();
        let world = |k: usize, uv: [f64; 2]| {
            let m = prepared.homography_at(analysis.index.time(k)).map(|row| row.map(f64::from));
            let [u, v] = project3(m, uv);
            project3(invert3(wobbling_warp(k)), [(u - 0.5) * W as f64, (v - 0.5) * H as f64])
        };
        let corners = [[0., 0.], [1., 0.], [1., 1.], [0., 1.]];
        let mut errors: Vec<f64> = (1..N).flat_map(|k| corners.map(|c| {
            let ([a, b], [x, y]) = (world(0, c), world(k, c));
            (a - x).hypot(b - y)
        })).collect();
        errors.sort_by(f64::total_cmp);
        (errors[errors.len() / 2], errors[errors.len() - 1], prepared)
    };
    let (median, worst, prepared) = corner_errors(StabilizeModel::Perspective);
    let report = prepared.report();
    let models = report.models.as_ref().unwrap();
    assert!(models.perspective_frames >= N - 2, "{:?}", models);
    assert_eq!(report.coverage_limited_frames, 0, "{report:?}");
    assert!(median <= 2. && worst <= 4., "perspective corners: median {median:.3}px, worst {worst:.3}px; {report:?}");
    let (median, worst, _) = corner_errors(StabilizeModel::Similarity);
    assert!(worst > 4., "the clip must defeat a similarity: median {median:.3}px, worst {worst:.3}px");
}

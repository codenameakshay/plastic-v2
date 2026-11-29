use plastic_core::layout::{Binding, Frame, Preset, clip_rect, cover};
use plastic_core::model::{Canvas, Content, Item, Look, Media, MediaKind, Project, Track, TrackKind, Transform, Transition};
use plastic_core::time::Time;
use std::collections::BTreeMap;
use std::process::Command;

#[test]
fn reframe_uses_slot_cover_and_keeps_full_canvas_cover_for_other_clips() {
    let root = std::env::temp_dir().join(format!("plastic-reframe-layout-{}", std::process::id()));
    let source = root.join("source.plastic");
    let dest = root.join("vertical.plastic");
    std::fs::create_dir_all(&root).unwrap();
    let media = root.join("stripes.png");
    let mut encoder = png::Encoder::new(std::fs::File::create(&media).unwrap(), 192, 108);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let row = [[255, 0, 0].repeat(72), [0, 255, 0].repeat(48), [0, 0, 255].repeat(72)].concat();
    encoder.write_header().unwrap().write_image_data(&row.repeat(108)).unwrap();

    let item = |id: &str, start, end, content| Item {
        id: id.into(), name: id.into(), start: Time::from_millis(start), end: Time::from_millis(end),
        content, hidden: false, z_index: 0.0, unsupported: Default::default(),
    };
    let track = |id: &str, kind, items| Track {
        unsupported: Default::default(),
        id: id.into(), name: id.into(), kind, items, visible: true, muted: false, locked: false, solo: false,
    };
    let still = || Content::Image { media: "stripes".into(), look: Look::default() };
    Project {
        id: "reframe-layout".into(), name: "Reframe layout".into(),
        canvas: Canvas { width: 1920, height: 1080, fps: 30, sample_rate: 48_000 },
        media: BTreeMap::from([("stripes".into(), Media {
            name: "stripes".into(), path: media, kind: MediaKind::Image { width: 192, height: 108 },
        })]),
        tracks: vec![
            track("layout", TrackKind::Layout, vec![item("switch", 250, 1000, Content::LayoutSwitch {
                preset: Preset::SplitVertical,
                slots: vec![Binding { slot_index: 1, track_id: "camera".into() }],
            })]),
            track("camera", TrackKind::Video, vec![item("bound", 0, 1000, still()), item("full", 1000, 2000, still())]),
        ],
        provenance: None, markers: Default::default(),
    }.save_new(&source).unwrap();
    let run = |args: &[&str]| {
        let result = Command::new(env!("CARGO_BIN_EXE_plastic")).current_dir(&root).args(args).output().unwrap();
        assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    };
    run(&["reframe", "source.plastic", "--aspect", "9:16", "--out", "vertical.plastic"]);
    let p = Project::load(&dest).unwrap();
    let canvas = (p.canvas.width, p.canvas.height);
    let transform = |index: usize| {
        let Content::Image { look, .. } = &p.tracks[1].items[index].content else { unreachable!() };
        look.transform
    };
    let frame = Frame::at(&p, Time::from_millis(500));
    let slot = frame.slot("camera").unwrap();
    assert_eq!(clip_rect(slot, frame.zoom, canvas), [0., 960., 1080., 1920.]);
    let rect = |t: Transform| {
        // 16:9 media contained on a 1080×1920 canvas is 1080×607.5 before scaling.
        let (x, y) = (540. + f64::from(t.x) * 1920. / 1080., 960. + f64::from(t.y) * 1920. / 1080.);
        let (dx, dy) = (540. * f64::from(t.scale), 303.75 * f64::from(t.scale));
        [x - dx, y - dy, x + dx, y + dy]
    };
    let mut bound = transform(0);
    cover(&mut bound, slot, canvas, (192, 108), 1920. / 1080.);
    let check_rect = |actual: [f64; 4], expected: [f64; 4]| {
        assert!(actual.into_iter().zip(expected).all(|(a, b)| (a - b).abs() < 0.01), "{actual:?} != {expected:?}");
    };
    // Slot cover scales by 960 / 108. Full-canvas cover scales by 1920 / 108.
    check_rect(rect(bound), [-313.3333, 960., 1393.3333, 1920.]);
    check_rect(rect(transform(1)), [-1166.6667, 0., 2246.6667, 1920.]);

    run(&["look", "vertical.plastic", "--at", "0.1,0.5,1.5", "--width", "270", "--out", "frames"]);
    let rgb = |file: &str, x: usize, y: usize| {
        let input = std::io::BufReader::new(std::fs::File::open(root.join(file)).unwrap());
        let mut reader = png::Decoder::new(input).read_info().unwrap();
        let mut frame = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut frame).unwrap();
        assert_eq!((info.width, info.height), (270, 480));
        let i = y * info.line_size + x * info.color_type.samples();
        <[u8; 3]>::try_from(&frame[i..i + 3]).unwrap()
    };
    assert_eq!(rgb("frames/frame-0.500.png", 33, 120), [0, 0, 0], "the unfilled top slot stays black");
    assert_eq!(rgb("frames/frame-0.500.png", 33, 360), [255, 0, 0], "slot cover retains the red side stripe");
    assert_eq!(rgb("frames/frame-0.100.png", 33, 120), [0, 255, 0], "the same clip covers the full canvas before its slot starts");
    assert_eq!(rgb("frames/frame-1.500.png", 33, 120), [0, 255, 0], "full-canvas cover crops the side stripe");

    // The second clip can draw in the layout before its nominal start during a connected dissolve.
    let mut p = Project::load(&source).unwrap();
    p.tracks[0].items[0].end = Time::from_millis(950);
    let dissolve = Transition { preset: "dissolve".into(), duration: Some(Time::from_millis(300)), direction: None, easing: None };
    let [outgoing, incoming] = &mut p.tracks[1].items[..] else { unreachable!() };
    let Content::Image { look, .. } = &mut outgoing.content else { unreachable!() };
    look.transition_out = Some(dissolve.clone());
    let Content::Image { look, .. } = &mut incoming.content else { unreachable!() };
    look.transition_in = Some(dissolve);
    p.save_new(&root.join("transition.plastic")).unwrap();
    run(&["reframe", "transition.plastic", "--aspect", "9:16", "--out", "transition-vertical.plastic"]);
    let p = Project::load(&root.join("transition-vertical.plastic")).unwrap();
    let at = Time::from_millis(900);
    assert!(Frame::at(&p, at).slot("camera").is_some());
    let layers = plastic_core::plan::plan_at(&p, at);
    let incoming = layers.iter().find(|layer| layer.item.id == "full").expect("incoming clip draws during pre-roll");
    assert_eq!(plastic_core::motion::animate(incoming.look.unwrap(), incoming.local).scale, 1.);
    let at = Time::from_millis(950);
    let layers = plastic_core::plan::plan_at(&p, at);
    let incoming = layers.iter().find(|layer| layer.item.id == "full").expect("the incoming clip is still in pre-roll");
    assert!(Frame::at(&p, at).slot("camera").is_none());
    assert!((plastic_core::motion::animate(incoming.look.unwrap(), incoming.local).scale - 3.160_494).abs() < 1e-4);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn reframe_from_a_relative_project_path_keeps_media_resolvable() {
    // Tests run in parallel threads; the counter keeps same-nanosecond fixtures apart.
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let root = std::env::temp_dir().join(format!(
        "plastic-reframe-relative-{}-{n}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let source = root.join("source.plastic");
    let media_dir = source.join("media");
    std::fs::create_dir_all(&media_dir).unwrap();
    std::fs::write(media_dir.join("still.png"), b"source media").unwrap();

    Project {
        id: "relative-reframe".into(),
        name: "Relative reframe".into(),
        canvas: Canvas { width: 16, height: 16, fps: 60, sample_rate: 48_000 },
        media: BTreeMap::from([(
            "still".into(),
            Media {
                name: "still.png".into(),
                path: "media/still.png".into(),
                kind: MediaKind::Image { width: 16, height: 16 },
            },
        )]),
        tracks: Vec::new(),
        provenance: None,
        markers: Default::default(),
    }
    .save_new(&source)
    .unwrap();

    let result = Command::new(env!("CARGO_BIN_EXE_plastic"))
        .current_dir(&root)
        .args(["reframe", "source.plastic", "--aspect", "9:16", "--out", "vertical.plastic"])
        .output()
        .unwrap();
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));

    let reframed = Project::load(&root.join("vertical.plastic")).unwrap();
    let media = reframed.media_path(&root.join("vertical.plastic"), "still").unwrap();
    assert!(media.is_absolute());
    assert_eq!(media, std::fs::canonicalize(source.join("media/still.png")).unwrap());
    assert!(media.is_file());

    std::fs::remove_dir_all(root).unwrap();
}

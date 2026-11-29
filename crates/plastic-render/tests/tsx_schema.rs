use plastic_core::{model::*, time::Time, tsx};
use plastic_render::export::{ExportOptions, Frames, export};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
};

struct Fixture {
    dir: PathBuf,
    project: Project,
}

impl Fixture {
    fn new() -> Self {
        // A per-process counter too: parallel tests can read the same nanosecond.
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "plastic-tsx-schema-{}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        let mut ppm = b"P6\n160 90\n255\n".to_vec();
        ppm.extend([80, 150, 60].repeat(160 * 90));
        fs::write(dir.join("green.ppm"), ppm).unwrap();
        let mut p = Project {
            id: "schema".into(),
            name: "Schema render".into(),
            canvas: Canvas {
                width: 160,
                height: 90,
                fps: 24,
                sample_rate: 48000,
            },
            tracks: vec![],
            provenance: None,
            markers: vec![],
            media: BTreeMap::new(),
        };
        p.media.insert(
            "green".into(),
            Media {
                name: "green".into(),
                path: "green.ppm".into(),
                kind: MediaKind::Image {
                    width: 160,
                    height: 90,
                },
            },
        );
        Self { dir, project: p }
    }

    fn make_clip(&mut self) {
        let video = Command::new("ffmpeg")
            .current_dir(&self.dir)
            .args([
                "-nostdin",
                "-v",
                "error",
                "-loop",
                "1",
                "-i",
                "green.ppm",
                "-t",
                "1",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
                "green.mp4",
            ])
            .output()
            .unwrap();
        assert!(
            video.status.success(),
            "{}",
            String::from_utf8_lossy(&video.stderr)
        );
        self.project.media.insert(
            "video".into(),
            Media {
                name: "video".into(),
                path: "green.mp4".into(),
                kind: MediaKind::Video {
                    width: 160,
                    height: 90,
                    duration: Time::from_millis(1000),
                    has_audio: false,
                },
            },
        );
    }

    fn apply(&self, current: &Project, source: &str) -> Project {
        tsx::apply(None, current, source, &self.dir, true)
            .unwrap()
            .project
    }

    fn round_trip(&self, p: &Project) -> Project {
        let read_back = self.apply(p, &tsx::print(p, "test"));
        assert_eq!(&read_back, p);
        read_back
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn pixels(project: Project, dir: &Path, w: u32, h: u32, k: u64) -> Vec<u8> {
    Frames::new(Arc::new(project), dir, w, h)
        .unwrap()
        .render(k)
        .unwrap()
        .to_vec()
}

#[test]
fn centered_source_reframe_renders_new_clips_and_stills_and_keeps_explicit_placement() {
    let mut f = Fixture::new();
    f.make_clip();
    let source = r#"<timeline aspect="9:16">
      <track id="picture" kind="video">
        <clip id="covered-video" src="video" start={0} end={1} />
        <image id="covered-image" src="green" start={1} end={2} />
        <image id="opted-out" src="green" start={2} end={3} autoReframe={false} />
        <image id="placed" src="green" start={3} end={4} transform={{x:0,y:0,scale:1,rotation:0}} />
      </track>
    </timeline>"#;
    let p = f.round_trip(&f.apply(&f.project, source));
    assert_eq!(f.apply(&p, source), p);
    let looks: Vec<_> = p.tracks[0]
        .items
        .iter()
        .map(|i| match &i.content {
            Content::Video { look, .. } | Content::Image { look, .. } => {
                (look.auto_reframe, look.transform.scale)
            }
            _ => unreachable!(),
        })
        .collect();
    assert_eq!(
        looks,
        [
            (Some(true), 256. / 81.),
            (Some(true), 256. / 81.),
            (Some(false), 1.),
            (None, 1.)
        ]
    );
    for (k, expected_green) in [(12, true), (36, true), (60, false), (84, false)] {
        let px = pixels(p.clone(), &f.dir, 90, 160, k);
        assert_eq!(px[(5 * 90 + 45) * 4 + 1] > 120, expected_green, "frame {k}");
        assert!(
            px[(80 * 90 + 45) * 4 + 1] > 120,
            "frame {k} does not show the media"
        );
    }
    let new_aspect = tsx::print(&p, "test").replace("9:16", "16:9");
    let wide = f.round_trip(&f.apply(&p, &new_aspect));
    assert_eq!((wide.canvas.width, wide.canvas.height), (1920, 1080));
    for item in &wide.tracks[0].items {
        if let Content::Video { look, .. } | Content::Image { look, .. } = &item.content {
            assert_eq!(look.transform.scale, 1.0);
        }
    }
    let px = pixels(wide, &f.dir, 160, 90, 36);
    assert!(px[(5 * 160 + 5) * 4 + 1] > 120);
}

#[test]
fn fresh_paths_frame_only_after_read_only_media_probe() {
    let mut f = Fixture::new();
    f.make_clip();
    let img = f.dir.join("fresh.png");
    let mut png = png::Encoder::new(fs::File::create(&img).unwrap(), 160, 90);
    png.set_color(png::ColorType::Rgb);
    png.set_depth(png::BitDepth::Eight);
    png.write_header()
        .unwrap()
        .write_image_data(&[80, 150, 60].repeat(160 * 90))
        .unwrap();
    let source = r#"<timeline aspect="9:16">
      <track id="picture" kind="video">
        <clip id="video" src="./green.mp4" start={0} end={1} />
        <image id="still" src="./fresh.png" start={1} end={2} />
        <image id="placed" src="./fresh.png" start={2} end={3} transform={{scale:1}} />
      </track>
    </timeline>"#;
    f.project.media.remove("video");
    let mut a = tsx::apply(None, &f.project, source, &f.dir, true).unwrap();
    assert_eq!(a.ingest.len(), 2);
    for path in &a.ingest {
        assert!(a.needs_framing_probe(path));
        let info = plastic_media::probe::probe(path).unwrap();
        let video = info.video.unwrap();
        let (width, height) = (video.width, video.height);
        for m in a.project.media.values_mut().filter(|m| m.path == *path) {
            m.kind = if path.extension().is_some_and(|ext| ext == "png") {
                MediaKind::Image { width, height }
            } else {
                MediaKind::Video {
                    width,
                    height,
                    duration: Time::from_secs_ms(info.duration),
                    has_audio: info.audio.is_some(),
                }
            };
        }
    }
    a.finish_ingested_framing();
    let p = f.round_trip(&a.project);
    for (k, covered) in [(12, true), (36, true), (60, false)] {
        let px = pixels(p.clone(), &f.dir, 90, 160, k);
        assert_eq!(px[(5 * 90 + 45) * 4 + 1] > 120, covered, "frame {k}");
        assert!(px[(80 * 90 + 45) * 4 + 1] > 120);
    }
}

#[test]
fn adjustment_mode_routes_effects_and_preserves_effect_options() {
    let f = Fixture::new();
    let source = r#"<timeline>
      <track id="grade" kind="adjustment">
        <adjustment id="fx" start={0} end={1} adjustmentKind="effect"
          effects={[{id:"edge",type:"vignette",intensity:1,radius:0.1,softness:0.2,editorNote:"keep"}]} />
        <adjustment id="lut" start={1} end={2} adjustmentKind="lut"
          effects={[{id:"dormant",type:"vignette",intensity:1,radius:0.1,softness:0.2}]} />
      </track>
      <track id="picture" kind="video"><image id="green" src="green" start={0} end={2} /></track>
    </timeline>"#;
    let p = f.round_trip(&f.apply(&f.project, source));
    let Content::Adjustment { effects, .. } = &p.tracks[0].items[0].content else {
        panic!("missing effect");
    };
    assert_eq!(effects[0]["id"], "edge");
    assert_eq!(effects[0]["type"], "vignette");
    assert_eq!(effects[0]["editorNote"], "keep");
    let fx = pixels(p.clone(), &f.dir, 160, 90, 12);
    let dormant = &p.tracks[0].items[1];
    assert_eq!(dormant.unsupported["adjustmentKind"], "lut");
    assert_eq!(dormant.unsupported["effects"][0]["id"], "dormant");
    let lut = pixels(p.clone(), &f.dir, 160, 90, 36);
    let green = |p: &[u8], x: usize, y: usize| p[(y * 160 + x) * 4 + 1];
    assert_eq!((green(&fx, 0, 0), green(&fx, 80, 45)), (0, 150));
    assert_eq!((green(&lut, 0, 0), green(&lut, 80, 45)), (150, 150));

    let opts = ExportOptions {
        out: f.dir.join("adjustments.mov"),
        frames: Some(36..37),
        bitrate_mbps: 4,
        repo_root: PathBuf::new(),
        code_workers: 1,
        cancel: Default::default(),
        codec: plastic_media::encode::Codec::ProRes,
        size: None,
        fps: None,
    };
    let stats = export(&p, &f.dir, &opts, &mut |_, _, _| {}).unwrap();
    assert_eq!(stats.frames, 1);

    let bad = source.replace("adjustmentKind=\"lut\"", "adjustmentKind=\"other\"");
    let err = export(&f.apply(&f.project, &bad), &f.dir, &opts, &mut |_, _, _| {}).unwrap_err();
    assert!(err.to_string().contains("attributes plastic cannot render"));
}

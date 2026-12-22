use plastic_core::{model::{Canvas, Project}, tsx};
use plastic_render::export::{ExportOptions, Frames, export};
use plastic_render::gpu::{Compositor, DrawLayer, LayerFx, Pixels};
use plastic_render::pass::{Post, ShaderPass, look_without_invalid_shaders, validate_shader};
use plastic_render::shader_presets;
use serde_json::json;
use std::{collections::{BTreeMap, BTreeSet}, fs, path::PathBuf, process::Command, sync::Arc};

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        // Tests run in parallel threads; the counter keeps same-nanosecond fixtures apart.
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let name = format!("r1-render-shader-{}-{n}-{}", std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos());
        let path = std::env::temp_dir().join(name);
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).expect("remove private shader fixture");
    }
}

fn project() -> Project {
    Project {
        id: "shader-proof".into(), name: "Shader proof".into(),
        canvas: Canvas { width: 64, height: 48, fps: 24, sample_rate: 48000 },
        media: BTreeMap::new(), tracks: vec![], markers: vec![], provenance: None,
    }
}

fn opts(dir: &Scratch) -> ExportOptions {
    ExportOptions {
        out: dir.0.join("shader.mov"), frames: Some(12..13), bitrate_mbps: 8, size: Some((64, 48)),
        repo_root: PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.."), code_workers: 1,
        cancel: Default::default(), codec: plastic_media::encode::Codec::ProRes, fps: Some(24),
    }
}

fn layer<'a>(key: &'a str, look: &'a plastic_core::model::Look, post: ShaderPass<'a>) -> DrawLayer<'a> {
    DrawLayer {
        key, look, version: 0, pixels: Pixels::Rgba { width: 1, height: 1, data: &[0; 4] },
        fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx { post: Some(Post::Shader(post)), ..Default::default() },
    }
}

fn pixel(frame: &[u8], w: usize, x: usize, y: usize) -> [u8; 4] {
    frame[(y*w+x)*4..(y*w+x)*4+4].try_into().unwrap()
}

#[test]
fn r1_render_shader_contract_binds_clock_resolution_vectors_uv_and_matte() {
    let mut gpu = Compositor::new(64, 48).unwrap();
    let look = Default::default();
    let params = BTreeMap::from([
        ("level".into(), vec![0.125]),
        ("range".into(), vec![0.25, 0.125]),
        ("rgb".into(), vec![0.125, 0.125, 0.25]),
        ("mixes".into(), vec![0.125, 0.125, 0.125, 0.125]),
    ]);
    let base = ShaderPass { source: "void main(){ fragColor = vec4(0,0,0.25,0.5); }",
        params: &Default::default(), time: 0., duration: 2., weight: 1., region: 0, matte: None };
    let probe = ShaderPass {
        source: "void main() { vec4 below = texture(u_input,v_uv); float m = texture(u_matte,v_uv).r;\n\
            fragColor = vec4(u_time/u_duration + u_progress + level + range.x,\n\
            u_resolution.y/192.0 + rgb.g + mixes.g + step(0.5, v_uv.y)*0.25,\n\
            below.b + below.a*0.25 + m*u_hasMatte*0.25, 1.0); }",
        params: &params, time: 0.5, matte: Some((1, 2, &[0, 255])), ..base
    };
    let frame = gpu.render(&[layer("base", &look, base), layer("probe", &look, probe)]).unwrap();
    let top = pixel(frame, 64, 32, 1);
    let bottom = pixel(frame, 64, 32, 46);
    for (actual, expected) in [(top, [223, 191, 159, 255]), (bottom, [223, 128, 96, 255])] {
        assert!(actual.into_iter().zip(expected).all(|(a, e)| a.abs_diff(e) <= 2), "{actual:?} != {expected:?}");
    }
    let no_matte = ShaderPass { matte: None, ..probe };
    let frame = gpu.render(&[layer("base", &look, base), layer("probe", &look, no_matte)]).unwrap();
    assert_eq!(pixel(frame, 64, 32, 1)[2], bottom[2]);
    let subject = ShaderPass { region: 1, ..probe };
    let frame = gpu.render(&[layer("base", &look, base), layer("probe", &look, subject)]).unwrap();
    assert_eq!(pixel(frame, 64, 32, 1), top);
    assert_eq!(pixel(frame, 64, 32, 46), [0, 0, 64, 255]);
}

#[test]
fn r1_render_look_skips_only_active_invalid_shaders_and_export_refuses_them() {
    let dir = Scratch::new();
    let source = r#"<timeline aspect="4:3">
      <track id="top">
        <shader id="accent" start={0} end={2} shaderComposition={{source:"void main(){fragColor=texture(u_input,v_uv)+vec4(0.25,0.,0.,0.);} "}} />
      </track>
      <track id="bad">
        <shader id="broken" start={0} end={1} shaderComposition={{source:"void main(){fragColor=vec4(notDeclared);}"}} />
        <shader id="later" start={1} end={2} shaderComposition={{source:"void main(){fragColor=vec4(alsoBroken);}"}} />
      </track>
      <track id="backdrop">
        <shader id="blue" start={0} end={2} shaderComposition={{source:"void main(){fragColor=vec4(0.,0.,1.,1.);}"}} />
      </track>
    </timeline>"#;
    let original = tsx::apply(None, &project(), source, &dir.0, true).unwrap().project;
    let mut snapshot = original.clone();
    let warnings = look_without_invalid_shaders(&mut snapshot, 24, &[12..13, 13..14]);
    assert_eq!(warnings.len(), 1);
    assert_eq!(warnings[0].item, "broken");
    assert!(warnings[0].error.contains("notDeclared") && warnings[0].error.contains("source line 1"));
    assert!(!original.tracks[1].items[0].hidden && !snapshot.tracks[1].items[1].hidden);
    let mut look = Frames::new(Arc::new(snapshot), &dir.0, 64, 48).unwrap();
    assert_eq!(pixel(look.render(12).unwrap(), 64, 30, 24), [64, 0, 255, 255]);
    let error = export(&original, &dir.0, &opts(&dir), &mut |_, _, _| {}).unwrap_err();
    assert!(error.to_string().contains("shader broken:") && !opts(&dir).out.exists(), "{error:#}");
}

#[test]
fn r1_render_catalog_presets_compile_round_trip_and_repaint() {
    let dir = Scratch::new();
    let catalog = shader_presets::catalog();
    assert_eq!(catalog.len(), 50);
    let mut seen = BTreeSet::new();
    for preset in catalog {
        assert!(seen.insert(&preset.id));
        let shader = preset.shader();
        validate_shader(&preset.id, &shader).unwrap_or_else(|e| panic!("{e:#}"));
        let (source, controls) = shader.source_and_controls();
        for name in shader.params.keys() {
            assert!(controls.get(name).and_then(|c| c.label.as_ref()).is_some(), "{} {name}", preset.id);
            assert!(source.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).any(|s| s == name),
                "{} unused param {name}", preset.id);
        }
    }
    let preset = shader_presets::get("aurora").unwrap();
    let source = r#"<timeline aspect="4:3"><track id="shader">
      <shader id="sky" start={0} end={2} shaderComposition={{template:"preset:aurora",params:{intensity:0.55}}} />
    </track></timeline>"#;
    let p = tsx::apply(None, &project(), source, &dir.0, true).unwrap().project;
    let project = tsx::apply(None, &p, tsx::print(&p, "preset"), &dir.0, true).unwrap().project;
    assert_eq!(project, p);
    let item = &project.tracks[0].items[0];
    assert_eq!(item.unsupported["shaderComposition"]["defaults"]["intensity"], json!(0.83_f32));
    let plastic_core::model::Content::Shader(shader) = &item.content else { panic!("missing preset shader") };
    assert_eq!(shader.params["intensity"], [0.55]);
    assert!(preset.tsx().contains("Aurora"));
    let mut frames = Frames::new(Arc::new(project), &dir.0, 64, 48).unwrap();
    let first = frames.render(0).unwrap().to_vec();
    let later = frames.render(24).unwrap();
    assert!(first.as_chunks::<4>().0.iter().zip(later.as_chunks::<4>().0)
        .filter(|(a,b)| a != b).count() > 500);
    assert!(later.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
}

#[test]
fn r1_render_shader_review_pixels_agree_with_decoded_export() {
    let dir = Scratch::new();
    let source = r#"<timeline aspect="4:3"><track id="top">
      <shader id="grade" start={0} end={2} shaderComposition={{source:"void main(){fragColor=vec4(0.5,u_progress,0.25,1.0);}"}} />
    </track></timeline>"#;
    let p = tsx::apply(None, &project(), source, &dir.0, true).unwrap().project;
    let mut frames = Frames::new(Arc::new(p.clone()), &dir.0, 64, 48).unwrap();
    let reviewed = pixel(frames.render(12).unwrap(), 64, 32, 24);
    assert!(reviewed[0].abs_diff(128) <= 1 && reviewed[1].abs_diff(64) <= 1 && reviewed[2].abs_diff(64) <= 1);
    let opts = opts(&dir);
    assert_eq!(export(&p, &dir.0, &opts, &mut |_, _, _| {}).unwrap().frames, 1);
    let decoded = Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-i"]).arg(&opts.out)
        .args(["-map", "0:v:0", "-pix_fmt", "rgba", "-f", "rawvideo", "pipe:1"]).output().unwrap();
    assert!(decoded.status.success(), "{}", String::from_utf8_lossy(&decoded.stderr));
    assert_eq!(decoded.stdout.len(), 64*48*4);
    let actual = pixel(&decoded.stdout, 64, 32, 24);
    assert!(reviewed.into_iter().zip(actual).all(|(a,b)| a.abs_diff(b) <= 5), "{reviewed:?} != {actual:?}");
}

#[test]
fn new_shader_presets_preserve_premultiplied_alpha_and_compile_sdr_and_hdr() {
    use plastic_render::gpu::{Compositor, DrawLayer, LayerFx, Pixels};
    use plastic_render::pass::{Post, ShaderPass};
    let new_ids = [
        "pencil-sketch", "slice-glitch", "spin-blur",
        "sparkles", "dust", "light-sweep", "light-streaks", "confetti", "speed-lines",
    ];
    let look = plastic_core::model::Look::default();

    // `slice-glitch` must not emit non-zero RGB where the sampled pixel is transparent (broken premultiplied alpha).
    {
        let (w, h) = (64u32, 36u32);
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w / 2 {
                let i = ((y * w + x) * 4) as usize;
                rgba[i..i + 4].copy_from_slice(&[240, 40, 240, 255]);
            }
        }
        let mut shader = shader_presets::get("slice-glitch").unwrap().shader();
        shader.params.insert("offset".into(), vec![0.0]);
        shader.params.insert("chance".into(), vec![1.0]);
        shader.params.insert("split".into(), vec![0.04]);
        let mut sdr = Compositor::new(w, h).unwrap();
        let img = DrawLayer {
            key: "img", version: 1, pixels: Pixels::Rgba { width: w, height: h, data: &rgba },
            look: &look, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx::default(),
        };
        let post = DrawLayer {
            key: "s:slice-glitch", version: 1, pixels: Pixels::Rgba { width: 1, height: 1, data: &[0; 4] },
            look: &look, fit: true, nudge_y: 0.0, alpha: 1.0,
            fx: LayerFx {
                post: Some(Post::Shader(ShaderPass {
                    source: &shader.source, params: &shader.params, time: 0.0, duration: 1.0,
                    weight: 1.0, region: 0, matte: None,
                })),
                ..Default::default()
            },
        };
        let out = sdr.render(&[img, post]).unwrap();
        // Pixels just right of the opaque left half have mid.a == 0, so RGB must stay 0 (premultiplied).
        for y in 0..h {
            let p = pixel(out, w as usize, (w / 2 + 1) as usize, y as usize);
            assert_eq!([p[0], p[1], p[2]], [0, 0, 0], "slice-glitch leaked unpremultiplied RGB into transparent pixel at {},{y}: {p:?}", w / 2 + 1);
        }
    }

    for (w, h) in [(64u32, 36u32), (36, 64), (48, 48)] {
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w / 2 {
                let i = ((y * w + x) * 4) as usize;
                rgba[i..i + 4].copy_from_slice(&[220, 40, 20, 255]);
            }
        }
        let mut sdr = Compositor::new(w, h).unwrap();
        let mut hdr = Compositor::new_hdr(w, h).ok();
        if let Some(h_comp) = hdr.as_mut() {
            h_comp.output_nv12(true).unwrap();
        }
        for id in new_ids {
            let preset = shader_presets::get(id).unwrap();
            let shader = preset.shader();
            if id == "pencil-sketch" {
                assert!(!shader.source.contains("smoothstep(0.75, 0.35"), "reversed smoothstep in {id}");
                assert!(!shader.source.contains("smoothstep(0.4, 0.1"), "reversed smoothstep in {id}");
            }
            if id == "speed-lines" {
                assert!(!shader.source.contains("atan(d.y, d.x)"), "unguarded atan(0, 0) in {id}");
            }
            for (t, dur) in [(0.0, 1.0), (1.0, 1.0)] {
                let img = DrawLayer {
                    key: "img", version: 1, pixels: Pixels::Rgba { width: w, height: h, data: &rgba },
                    look: &look, fit: true, nudge_y: 0.0, alpha: 1.0, fx: LayerFx::default(),
                };
                let post = DrawLayer {
                    key: id, version: 1, pixels: Pixels::Rgba { width: 1, height: 1, data: &[0; 4] },
                    look: &look, fit: true, nudge_y: 0.0, alpha: 1.0,
                    fx: LayerFx {
                        post: Some(Post::Shader(ShaderPass {
                            source: &shader.source, params: &shader.params, time: t, duration: dur,
                            weight: 1.0, region: 0, matte: None,
                        })),
                        ..Default::default()
                    },
                };
                let layers = [img, post];
                let out_sdr = sdr.render(&layers).unwrap();
                assert_eq!(out_sdr.len(), (w * h * 4) as usize);
                if let Some(h_comp) = hdr.as_mut() {
                    let _ = h_comp.render(&layers).unwrap();
                }
            }
        }
    }
}

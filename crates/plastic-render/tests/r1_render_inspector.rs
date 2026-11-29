use plastic_core::{
    model::{Canvas, Content, Look, Project, TextAlign, TextDecoration, TextStyle, Transform, TransformAnchor},
    motion, time::Time, tsx,
};
use plastic_render::{
    export::Frames,
    gpu::{Compositor, DrawLayer, LayerFx, Pixels},
    pass::{Effects, Post},
    text::{TextPaintOptions, TextPainter, TextRaster},
};
use serde_json::json;
use std::{collections::BTreeMap, sync::Arc};

fn project() -> Project {
    Project {
        id: "inspector-proof".into(), name: "Inspector proof".into(),
        canvas: Canvas { width: 96, height: 72, fps: 24, sample_rate: 48000 },
        media: BTreeMap::new(), tracks: vec![], markers: vec![], provenance: None,
    }
}

fn pixel(rgba: &[u8], width: usize, x: usize, y: usize) -> &[u8] {
    &rgba[(y*width+x)*4..(y*width+x)*4+4]
}

fn swatch<'a>(look: &'a Look, data: &'a [u8]) -> DrawLayer<'a> {
    DrawLayer {
        key: "red", look, version: 0, pixels: Pixels::Rgba { width: 16, height: 8, data },
        fit: false, nudge_y: 0.0, alpha: 1.0, fx: LayerFx::default(),
    }
}

#[test]
fn r1_render_anchor_round_trips_and_keeps_the_corner_fixed_under_scale_and_rotation() {
    let dir = std::env::temp_dir();
    let authored = r#"<timeline aspect="4:3"><track id="title"><text id="t" textContent="Pivot"
        start={0} end={2} transform={{anchor:{x:-0.5,y:-0.5},scale:2}} /></track></timeline>"#;
    let p = tsx::apply(None, &project(), authored, &dir, true).unwrap().project;
    let printed = tsx::print(&p, "anchor");
    let replay = tsx::apply(None, &p, &printed, &dir, true).unwrap().project;
    assert_eq!(p, replay);
    let Content::Text { look, .. } = &replay.tracks[0].items[0].content else { panic!("missing title") };
    assert_eq!(look.anchor, Some(TransformAnchor { x: -0.5, y: -0.5 }));
    let rgba = [255, 0, 0, 255].repeat(16*8);
    let mut gpu = Compositor::new(64, 48).unwrap();
    let zoom = gpu.render(&[swatch(look, &rgba)]).unwrap();
    assert_eq!(pixel(zoom, 64, 25, 21)[0], 255);
    assert_eq!(pixel(zoom, 64, 22, 21)[0], 0);
    assert_eq!(pixel(zoom, 64, 53, 33)[0], 255);
    let rotate = Look { transform: Transform { rotation: 90.0, ..Default::default() }, anchor: look.anchor, ..Default::default() };
    let turned = gpu.render(&[swatch(&rotate, &rgba)]).unwrap();
    assert_eq!(pixel(turned, 64, 17, 34)[0], 255);
    assert_eq!(pixel(turned, 64, 25, 21)[0], 0);
}

fn adjustment(rough: f32, shift: f32, count: u32, amount: f32) -> String {
    format!(r#"<timeline aspect="4:3">
      <track id="effect" kind="adjustment"><adjustment id="paper" start={{0}} end={{1}} adjustmentKind="effect"
      effects={{[{{type:"paper-cutout",roughness:{rough},shift:{shift},tiles:{count},intensity:{amount},animate:false}}]}} /></track>
      <track id="video"><shader id="gradient" start={{0}} end={{2}}
      shaderComposition={{{{source:"void main(){{fragColor=vec4(v_uv.x*0.55,v_uv.y*0.4,0.2,1.0);}}"}}}} /></track>
    </timeline>"#)
}

#[test]
fn r1_render_paper_cutout_draws_rough_raised_seams_over_the_picture() {
    let dir = std::env::temp_dir();
    let render = |rough, shift, count, amount| {
        let source = adjustment(rough, shift, count, amount);
        let p = tsx::apply(None, &project(), source, &dir, true).unwrap().project;
        let replay = tsx::apply(None, &p, tsx::print(&p, "paper"), &dir, true).unwrap().project;
        assert_eq!(p, replay);
        Frames::new(Arc::new(replay), &dir, 96, 72).unwrap().render(12).unwrap().to_vec()
    };
    let bare = render(0.0, 0.0, 4, 0.0);
    let smooth = render(0.0, 0.0, 4, 1.0);
    let ragged = render(1.0, 0.0, 4, 1.0);
    let bright = |px: &[u8]| px.as_chunks::<4>().0.iter().filter(|p| p[2] > 130).count();
    assert_eq!(bright(&bare), 0);
    assert!(bright(&smooth) > 25 && bright(&ragged) > bright(&smooth) * 2);
    let moved = render(1.0, 0.1, 4, 1.0);
    assert!(ragged.as_chunks::<4>().0.iter().zip(moved.as_chunks::<4>().0)
        .filter(|(a,b)| a[2] < 60 && b[2] < 60 && a[0].abs_diff(b[0]) > 1).count() > 150);
    let more = render(1.0, 0.1, 7, 1.0);
    assert!(bright(&more) > bright(&moved));
}

#[test]
fn r1_render_tile_shift_changes_sampling_without_paper_edges() {
    let pixels: Vec<_> = (0..96*72).flat_map(|n| {
        let x = n % 96;
        [(x*2) as u8, ((n/96)*3) as u8, 6, 255]
    }).collect();
    let mut gpu = Compositor::new(96, 72).unwrap();
    let look = Look::default();
    let base = || DrawLayer { pixels: Pixels::Rgba { width: 96, height: 72, data: &pixels }, ..swatch(&look, &pixels) };
    let draw = |gpu: &mut Compositor, effects| {
        let post = DrawLayer { key: "fx", pixels: Pixels::Rgba { width: 1, height: 1, data: &[0; 4] },
            fx: LayerFx { post: Some(Post::Effects(effects)), ..Default::default() }, ..swatch(&look, &pixels) };
        gpu.render(&[base(), post]).unwrap().to_vec()
    };
    let effect = |tiles, amount| Effects::from_json(&[json!({"type":"tile-shift","tiles":tiles,"shift":amount})], 0.0);
    let bare = gpu.render(&[base()]).unwrap().to_vec();
    assert_eq!(draw(&mut gpu, effect(4, 0.0)), bare);
    let shifted = draw(&mut gpu, effect(4, 0.1));
    assert!(shifted.as_chunks::<4>().0.iter().all(|p| p[2] == 6 && p[3] == 255));
    assert!(shifted.as_chunks::<4>().0.iter().zip(bare.as_chunks::<4>().0)
        .filter(|(a,b)| a[0] != b[0]).count() > 1000);
    assert_ne!(draw(&mut gpu, effect(7, 0.1)), shifted);
}

#[test]
fn r1_render_paper_cutout_ramps_against_the_item_window() {
    let recipe = [json!({"type":"paper-cutout","entryDuration":1,"exitDuration":0.5})];
    let data = [20, 30, 40, 255].repeat(16*8);
    let look = Look::default();
    let mut gpu = Compositor::new(64, 48).unwrap();
    let bare = gpu.render(&[swatch(&look, &data)]).unwrap().to_vec();
    let mut render = |timeline, local| {
        let post = DrawLayer { key: "timed", pixels: Pixels::Rgba { width: 1, height: 1, data: &[0; 4] },
            fx: LayerFx { post: Some(Post::Effects(Effects::from_placement(&recipe, timeline, local, 4.0))), ..Default::default() },
            ..swatch(&look, &data) };
        gpu.render(&[swatch(&look, &data), post]).unwrap().to_vec()
    };
    assert_eq!(render(20.0, 0.0), bare);
    assert_eq!(render(24.0, 4.0), bare);
    let middle = render(22.0, 2.0);
    assert_ne!(middle, bare);
    let entering = render(20.25, 0.25);
    assert_eq!(entering, render(23.875, 3.875));
    assert_ne!(entering, middle);
}

#[test]
fn r1_render_title_justifies_only_soft_wrapped_lines() {
    let mut painter = TextPainter::new();
    let plain = TextStyle { font_size: 40.0, align: TextAlign::Left, paragraph_width: Some(160.0), ..Default::default() };
    let text = "Hi Hi WWWW\nHi Hi";
    let left = painter.paint(text, &plain, 600, 1080, TextPaintOptions::default());
    let justified = painter.paint(text, &TextStyle { align: TextAlign::Justify, ..plain }, 600, 1080, TextPaintOptions::default());
    assert_eq!((left.width, left.height), (justified.width, justified.height));
    let w = left.width as usize;
    let end = |raster: &TextRaster| raster.rgba.chunks_exact(w*4).take(54)
        .filter_map(|row| row.as_chunks::<4>().0.iter().rposition(|p| p[3] > 100)).max().unwrap();
    assert!(end(&justified) > end(&left) + 35);
    assert_eq!(&left.rgba[w*4*100..], &justified.rgba[w*4*100..], "hard break and final lines are ragged");
}

#[test]
fn r1_render_title_decorations_round_trip_and_draw_at_distinct_heights() {
    let dir = std::env::temp_dir();
    let source = r#"<timeline aspect="4:3"><track id="title"><text id="t" textContent="I I"
        start={0} end={2} textAlign="justify" textDecoration="line-through" /></track></timeline>"#;
    let p = tsx::apply(None, &project(), source, &dir, true).unwrap().project;
    let replay = tsx::apply(None, &p, tsx::print(&p, "title-format"), &dir, true).unwrap().project;
    assert_eq!(p, replay);
    let Content::Text { style, .. } = &replay.tracks[0].items[0].content else { panic!("missing title") };
    assert_eq!((style.align, style.decoration), (TextAlign::Justify, TextDecoration::LineThrough));
    let mut painter = TextPainter::new();
    let test_dec = |painter: &mut TextPainter, decoration| {
        let style = TextStyle { decoration, font_size: 50.0, ..Default::default() };
        let text = painter.paint("I I", &style, 600, 1080, TextPaintOptions::default());
        text.rgba.chunks_exact(text.width as usize*4).position(|r| {
            r.as_chunks::<4>().0.iter().filter(|p| p[3] > 245).count() > 34
        })
    };
    let underline = test_dec(&mut painter, TextDecoration::Underline).unwrap();
    let strike = test_dec(&mut painter, TextDecoration::LineThrough).unwrap();
    assert!(underline > strike + 12);
    assert_eq!(test_dec(&mut painter, TextDecoration::None), None);
}

#[test]
fn r1_render_title_shadow_uses_signed_offsets_without_unbounded_allocation() {
    let mut painter = TextPainter::new();
    let bare = TextStyle { font_size: 60.0, ..Default::default() };
    let normal = painter.paint("H", &bare, 640, 1080, TextPaintOptions::default());
    let shadow = TextStyle { shadow_color: Some("#ff0000".into()), shadow_x: 155.0, shadow_y: -37.0, ..bare };
    let painted = painter.paint("H", &shadow, 640, 1080, TextPaintOptions::default());
    let width = painted.width as usize;
    let centroid = |red: bool| {
        let (x, y, total) = painted.rgba.as_chunks::<4>().0.iter().enumerate()
            .filter(|(_, px)| px[0] > 245 && (px[1] < 10) == red)
            .fold((0, 0, 0), |(x, y, n), (i, _)| (x+i%width,y+i/width,n+1));
        (x as f32/total as f32, y as f32/total as f32)
    };
    let white = centroid(false);
    let red = centroid(true);
    assert!((red.0-white.0-155.0).abs() < 0.01 && (red.1-white.1+37.0).abs() < 0.01);
    let extreme = TextStyle { shadow_x: -1.0e20, shadow_y: 1.0e20, ..shadow };
    let bounded = painter.paint("H", &extreme, 640, 1080, TextPaintOptions::default());
    assert_eq!((bounded.width, bounded.height, bounded.font_px), (normal.width, normal.height, normal.font_px));
    assert_eq!(bounded.rgba, normal.rgba);
}

#[test]
fn r1_render_title_in_and_out_timing_survives_tsx_and_renders_the_authored_pose() {
    let source = r#"<timeline aspect="4:3"><track id="title"><text id="t" textContent="MOVE"
      start={0} end={4} fontSize={190} textAnimation={{preset:"rise",duration:1,delay:0.25,easing:"linear"}}
      textAnimationOut={{preset:"fade",duration:1,delay:0.25,easing:"ease-in"}} /></track></timeline>"#;
    let dir = std::env::temp_dir();
    let p = tsx::apply(None, &project(), source, &dir, true).unwrap().project;
    let replay = tsx::apply(None, &p, tsx::print(&p, "text-anim"), &dir, true).unwrap().project;
    assert_eq!(p, replay);
    let Content::Text { text, style, .. } = &p.tracks[0].items[0].content else { panic!("missing title") };
    let mut painter = TextPainter::new();
    let mut gpu = Compositor::new(96, 72).unwrap();
    let mut draw = |ms| {
        let (text, fx) = motion::text_frame(text, style, Time::from_millis(ms), Time::from_millis(4000));
        let fx = fx.unwrap();
        let raster = painter.paint(&text, style, 96, 72, TextPaintOptions {
            chars: fx.chars, blur: fx.blur, border_progress: fx.border_progress, ..Default::default()
        });
        let look = Look::default();
        let layer = DrawLayer { pixels: Pixels::Rgba { width: raster.width, height: raster.height, data: &raster.rgba },
            alpha: fx.opacity, nudge_y: fx.dy, version: ms as u64, ..swatch(&look, &raster.rgba) };
        let frame = gpu.render(&[layer]).unwrap();
        frame.as_chunks::<4>().0.iter().map(|p| p[0]).max().unwrap()
    };
    assert_eq!(draw(200), 0);
    assert!(draw(900).abs_diff(166) < 4);
    assert_eq!(draw(2000), 255);
    assert!(draw(3250).abs_diff(64) < 4);
    assert_eq!(draw(3900), 0);
}

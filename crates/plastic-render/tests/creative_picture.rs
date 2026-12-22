//! Mattes, blends, echoes, tilt and transitions rendered end to end from timeline TSX, the way an
//! agent writes them. Small solid pictures keep every expected colour exact.
use plastic_core::model::{Content, Project};
use plastic_core::time::Time;
use plastic_render::export::Frames;
use serde_json::json;
use std::path::PathBuf;
use std::sync::Arc;

const W: u32 = 64;
const H: u32 = 36;

struct Dir(PathBuf);

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A project folder with solid stills named after their colours, and `left`: white left half, black right half.
fn dir(tag: &str) -> Dir {
    let dir = std::env::temp_dir().join(format!("plastic-creative-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let still = |name: &str, color: &dyn Fn(u32, u32) -> [u8; 3]| {
        let mut encoder = png::Encoder::new(std::fs::File::create(dir.join(format!("{name}.png"))).unwrap(), W, H);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let rgb: Vec<u8> = (0..H).flat_map(|y| (0..W).map(move |x| (x, y))).flat_map(|(x, y)| color(x, y)).collect();
        encoder.write_header().unwrap().write_image_data(&rgb).unwrap();
    };
    still("red", &|_, _| [200, 0, 0]);
    still("blue", &|_, _| [0, 0, 200]);
    still("mix", &|_, _| [200, 100, 50]);
    still("grey", &|_, _| [100, 100, 100]);
    still("left", &|x, _| if x < W / 2 { [255; 3] } else { [0; 3] });
    Dir(dir)
}

fn project(dir: &Dir, tracks: &str) -> Project {
    let media: serde_json::Map<_, _> = ["red", "blue", "mix", "grey", "left"].map(|name| (name.to_string(),
        json!({"name": name, "path": format!("{name}.png"), "type": "image", "width": W, "height": H}))).into_iter().collect();
    let base: Project = serde_json::from_value(json!({"id": "p", "name": "p",
        "canvas": {"width": W, "height": H, "fps": 30, "sample_rate": 48000}, "media": media, "tracks": []})).unwrap();
    let source = format!("<timeline aspect=\"16:9\">{tracks}</timeline>");
    let applied = plastic_core::tsx::apply(None, &base, source.as_str(), &dir.0, true).unwrap();
    assert!(applied.project.tracks.iter().flat_map(|t| &t.items).all(|i| i.unsupported.keys().all(|k| i.inert_source_attribute(k))));
    applied.project
}

fn frames(dir: &Dir, project: Project) -> Frames {
    Frames::new(Arc::new(project), &dir.0, W, H).unwrap()
}

fn px(frame: &[u8], x: u32, y: u32) -> [i32; 3] {
    let i = ((y * W + x) * 4) as usize;
    [frame[i], frame[i + 1], frame[i + 2]].map(i32::from)
}

fn near(got: [i32; 3], want: [i32; 3]) {
    assert!(got.iter().zip(want).all(|(g, w)| (g - w).abs() <= 2), "{got:?} is not {want:?}");
}

const RED: [i32; 3] = [200, 0, 0];
const BLUE: [i32; 3] = [0, 0, 200];

#[test]
fn a_track_matte_shows_the_layer_only_inside_the_other_item() {
    let dir = dir("matte");
    let render = |matte: &str| {
        let p = project(&dir, &format!(r#"<track id="a"><image id="top" src="red" start={{0}} end={{1}} trackMatte={{{{item:"shape"{matte}}}}} /></track>
            <track id="b"><image id="shape" src="left" start={{0}} end={{1}} /></track>
            <track id="c"><image src="blue" start={{0}} end={{1}} /></track>"#));
        let frame = frames(&dir, p).render(3).unwrap().to_vec();
        (px(&frame, 8, 18), px(&frame, 56, 18))
    };
    assert_eq!(render(r#",mode:"luma""#), (RED, BLUE));
    assert_eq!(render(r#",mode:"luma",invert:true"#), (BLUE, RED));
    // The still is opaque, so its alpha covers the frame. The shape itself never draws.
    assert_eq!(render(""), (RED, RED));
}

#[test]
fn a_cut_through_the_matte_or_the_layer_keeps_the_matte() {
    let dir = dir("matte-cut");
    let mut p = project(&dir, r#"<track id="a"><image id="top" src="red" start={0} end={1} trackMatte={{item:"shape",mode:"luma"}} /></track>
        <track id="b"><image id="shape" src="left" start={0} end={1} /></track><track id="c"><image src="blue" start={0} end={1} /></track>"#);
    for item in ["shape", "top"] {
        plastic_core::ops::apply(&mut p, &plastic_core::ops::Op::Split { item: item.into(), at: Time::from_millis(500) }).unwrap();
    }
    let mut frames = frames(&dir, p);
    for k in [3, 20] {
        let frame = frames.render(k).unwrap();
        assert_eq!((px(frame, 8, 18), px(frame, 56, 18)), (RED, BLUE), "frame {k}");
    }
}

#[test]
fn new_blend_modes_match_their_formulas() {
    let dir = dir("blend");
    let render = |mode: &str| {
        let p = project(&dir, &format!(r#"<track id="a"><image src="mix" start={{0}} end={{1}} blendMode="{mode}" /></track>
            <track id="b"><image src="grey" start={{0}} end={{1}} /></track>"#));
        px(frames(&dir, p).render(0).unwrap(), 30, 18)
    };
    for (mode, want) in [("add", [255, 200, 150]), ("subtract", [0, 0, 50]), ("difference", [100, 0, 50]),
        ("exclusion", [143, 122, 111]), ("hard-light", [188, 78, 39]), ("linear-light", [245, 45, 0]), ("soft-light", [134, 87, 63]),
        // Grey has no hue or saturation to give, and `mix` over grey keeps grey's luminosity of 100.
        ("hue", [100, 100, 100]), ("saturation", [100, 100, 100]), ("color", [176, 76, 26]), ("luminosity", [125, 125, 125])] {
        let got = render(mode);
        assert!(got.iter().zip(want).all(|(g, w): (&i32, i32)| (g - w).abs() <= 2), "{mode}: {got:?} is not {want:?}");
    }
}

#[test]
fn a_new_blend_mode_on_the_bottom_layer_leaves_the_picture_as_it_is() {
    let dir = dir("blend-bottom");
    for mode in ["soft-light", "difference", "subtract", "color"] {
        let p = project(&dir, &format!(r#"<track id="a"><image src="mix" start={{0}} end={{1}} blendMode="{mode}" /></track>"#));
        near(px(frames(&dir, p).render(0).unwrap(), 30, 18), [200, 100, 50]);
    }
}

#[test]
fn echoes_trail_a_moving_layer_and_a_split_plays_them_from_its_own_start() {
    let dir = dir("echo");
    let render = |echo: &str| {
        let p = project(&dir, &format!(r#"<track id="a"><image src="red" start={{0}} end={{1}} transform={{{{scale:0.2}}}} {echo}
            keyframeTracks={{[{{property:"x",keyframes:[{{time:0,value:-720}},{{time:1,value:720}}]}}]}} /></track>"#));
        let frame = frames(&dir, p).render(15).unwrap().to_vec();
        (0..W).map(|x| px(&frame, x, 18)[0]).collect::<Vec<_>>()
    };
    let (plain, echoed) = (render(""), render("echo={{count:2,delay:0.2,decay:0.5}}"));
    assert_eq!((plain[32], plain[22], plain[13]), (200, 0, 0));
    assert_eq!(echoed[32], 200);
    assert!((echoed[22] - 100).abs() <= 2 && (echoed[13] - 50).abs() <= 2, "{echoed:?}");
}

#[test]
fn posterized_time_holds_the_motion_between_steps() {
    let dir = dir("posterize");
    let p = project(&dir, r#"<track id="a"><image src="red" start={0} end={1} transform={{scale:0.2}} posterizeTime={{fps:5}}
        keyframeTracks={[{property:"x",keyframes:[{time:0,value:-720},{time:1,value:720}]}]} /></track>"#);
    let mut frames = frames(&dir, p);
    let mut shot = |k| frames.render(k).unwrap().to_vec();
    let (a, b, c) = (shot(6), shot(11), shot(12));
    assert_eq!(a, b);
    assert_ne!(b, c);
}

#[test]
fn a_tilt_shrinks_the_far_side_and_stretch_scales_one_axis() {
    let dir = dir("tilt");
    let render = |attrs: &str| {
        let p = project(&dir, &format!(r#"<track id="a"><image src="red" start={{0}} end={{1}} transform={{{{scale:0.6}}}} {attrs} /></track>"#));
        let frame = frames(&dir, p).render(0).unwrap().to_vec();
        let column = |x| (0..H).filter(|&y| px(&frame, x, y)[0] > 100).count();
        let row = |y| (0..W).filter(|&x| px(&frame, x, y)[0] > 100).count();
        (column(24), column(40), row(18))
    };
    let (near_side, far_side, width) = render("tilt={{y:50}}");
    assert!(near_side > far_side + 1 && width < 34, "{near_side} {far_side} {width}");
    let (plain, _, plain_width) = render("");
    let (tall, _, narrow) = render("stretch={{x:0.5,y:1.5}}");
    assert!(tall > plain * 5 / 4 && narrow < plain_width * 3 / 4);
}

#[test]
fn connected_reveals_never_show_black_and_a_wipe_keeps_the_crop() {
    let dir = dir("reveal");
    for preset in ["iris", "clock-wipe", "blinds"] {
        let p = project(&dir, &format!(r#"<track id="a"><image src="red" start={{0}} end={{1}} transitionOut={{{{presetId:"{preset}",duration:0.5}}}} />
            <image src="blue" start={{1}} end={{2}} transitionIn={{{{presetId:"{preset}",duration:0.5}}}} /></track>"#));
        let mut frames = frames(&dir, p);
        let frame = frames.render(23).unwrap();
        let (mut red, mut blue) = (0, 0);
        for (x, y) in (0..H).flat_map(|y| (0..W).map(move |x| (x, y))) {
            let [r, _, b] = px(frame, x, y);
            assert!(r + b >= 150, "{preset}: hole at {x},{y}");
            red += i32::from(r > 150);
            blue += i32::from(b > 150);
        }
        assert!(red > 200 && blue > 200, "{preset}: {red} {blue}");
    }
    let p = project(&dir, r#"<track id="a"><image src="red" start={0} end={1} crop={{left:50,right:0,top:0,bottom:0}} transitionIn={{presetId:"wipe-right",duration:1,easing:"linear"}} /></track>"#);
    let mut frames = frames(&dir, p);
    let frame = frames.render(15).unwrap();
    assert_eq!((px(frame, 16, 18), px(frame, 40, 18), px(frame, 60, 18)), ([0; 3], RED, [0; 3]));
}

#[test]
fn the_page_curl_ripple_and_luma_wipe_go_from_one_shot_to_the_other_without_holes() {
    let dir = dir("curl");
    for preset in ["page-curl", "ripple", "luma-wipe", "mask-glitch"] {
        let p = project(&dir, &format!(r#"<track id="a"><image src="red" start={{0}} end={{1}} transitionOut={{{{presetId:"{preset}",duration:0.5,easing:"linear"}}}} />
            <image src="blue" start={{1}} end={{2}} transitionIn={{{{presetId:"{preset}",duration:0.5,easing:"linear"}}}} /></track>"#));
        let mut frames = frames(&dir, p);
        let mut blue_before = 0;
        for k in [15, 18, 21, 24, 27, 29] {
            let frame = frames.render(k).unwrap();
            let mut blue = 0;
            for (x, y) in (0..H).flat_map(|y| (0..W).map(move |x| (x, y))) {
                let [r, _, b] = px(frame, x, y);
                assert!(r + b >= 100, "{preset}: hole at {x},{y} of frame {k}");
                blue += i32::from(b > 120 && r < 120);
            }
            // Glitch blocks jump about, so only the end counts there.
            assert!(blue >= blue_before || preset == "mask-glitch", "{preset}: the new shot shrank at frame {k}");
            blue_before = blue;
        }
        assert!(blue_before > (W * H) as i32 * 8 / 10, "{preset}: {blue_before}");
        near(px(frames.render(40).unwrap(), 32, 18), BLUE);
    }
}

#[test]
fn cropped_clips_keep_crop_during_mask_glitch_ripple_and_page_curl() {
    let dir = dir("crop-tr");
    // Left half red, right half bright green; cropped to right:50 so only red should ever appear.
    let mut encoder = png::Encoder::new(std::fs::File::create(dir.0.join("split.png")).unwrap(), W, H);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let rgb: Vec<u8> = (0..H).flat_map(|_| (0..W).flat_map(|x| if x < W / 2 { [200, 0, 0] } else { [0, 220, 0] })).collect();
    encoder.write_header().unwrap().write_image_data(&rgb).unwrap();

    for preset in ["mask-glitch", "ripple", "page-curl"] {
        let mut p = project(&dir, &format!(
            r#"<track id="a"><image src="red" start={{0}} end={{1}} crop={{{{right:50}}}} transitionOut={{{{presetId:"{preset}",duration:0.5,easing:"linear"}}}} />
            <image src="red" start={{1}} end={{2}} crop={{{{right:50}}}} transitionIn={{{{presetId:"{preset}",duration:0.5,easing:"linear"}}}} /></track>"#
        ));
        p.media.insert("split".into(), serde_json::from_value(json!({"name": "split", "path": "split.png", "type": "image", "width": W, "height": H})).unwrap());
        for item in &mut p.tracks[0].items {
            if let Content::Image { media, .. } = &mut item.content { *media = "split".into(); }
        }
        let mut frames = frames(&dir, p);
        for k in [16, 20, 24, 28] {
            let frame = frames.render(k).unwrap();
            for y in 0..H {
                for x in 0..W {
                    let [r, g, b] = px(frame, x, y);
                    // Red picture or white paper back always has g <= r and g == b; leaked green raises g above both.
                    assert!(g <= r + 10 && g <= b + 10, "{preset}: cropped-off green pixel leaked at {x},{y} of frame {k}: {:?}", [r, g, b]);
                }
            }
        }
    }
}

#[test]
fn page_curl_between_different_aspect_ratios_has_no_seam() {
    let dir = dir("curl-aspect");
    // 4:3 pillarboxed (48x36 inside 64x36) red still.
    let mut encoder = png::Encoder::new(std::fs::File::create(dir.0.join("narrow.png")).unwrap(), 48, H);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let rgb = [200u8, 0, 0].repeat(48 * H as usize);
    encoder.write_header().unwrap().write_image_data(&rgb).unwrap();

    // 16:9 outgoing -> 4:3 incoming: inside the overlapping 4:3 area (x in 10..54), no pixel may drop to black.
    let mut p = project(&dir, r#"<track id="a"><image src="red" start={0} end={1} transitionOut={{presetId:"page-curl",duration:0.5,easing:"linear"}} />
        <image src="blue" start={1} end={2} transitionIn={{presetId:"page-curl",duration:0.5,easing:"linear"}} /></track>"#);
    p.media.insert("narrow".into(), serde_json::from_value(json!({"name": "narrow", "path": "narrow.png", "type": "image", "width": 48, "height": H})).unwrap());
    if let Content::Image { media, .. } = &mut p.tracks[0].items[1].content { *media = "narrow".into(); }
    let mut frames = frames(&dir, p);
    for k in [17, 20, 23, 26] {
        let frame = frames.render(k).unwrap();
        for y in 2..H - 2 {
            for x in 10..54 {
                let [r, _, b] = px(frame, x, y);
                assert!(r + b >= 80, "16:9->4:3 page-curl hole at {x},{y} of frame {k}: {:?}", px(frame, x, y));
            }
        }
    }
}

#[test]
fn letters_arrive_in_order_and_end_as_the_plain_title() {
    let dir = dir("letters");
    let render = |attrs: &str, k: u64| {
        let p = project(&dir, &format!(r##"<track id="a"><text start={{0}} end={{2}} textContent="MMMM" fontSize={{300}} fontWeight={{900}} {attrs} /></track>"##));
        frames(&dir, p).render(k).unwrap().to_vec()
    };
    let ink = |frame: &[u8], from: usize, to: usize| (0..H as usize).flat_map(|y| (from..to).map(move |x| (x, y)))
        .map(|(x, y)| u64::from(frame[(y * W as usize + x) * 4])).sum::<u64>();
    let half = W as usize / 2;
    let plain = render("", 45);
    for preset in ["per-letter", "wave"] {
        let attrs = format!(r#"textAnimation={{{{preset:"{preset}",duration:1}}}}"#);
        let early = render(&attrs, 6);
        assert!(ink(&early, 0, half) > ink(&early, half, half * 2) + 500, "{preset}: the first letters come first");
        assert_eq!(render(&attrs, 45), plain, "{preset} settles on the plain title");
    }
    assert_ne!(render(r#"textAnimation={{preset:"scramble",duration:1}}"#, 6), plain);
    assert_eq!(render(r#"textAnimation={{preset:"scramble",duration:1}}"#, 45), plain);
}

#[test]
fn a_text_exit_fades_the_title_out() {
    let dir = dir("exit");
    let p = project(&dir, r##"<track id="a"><text start={0} end={1} textContent="MMMM" fontSize={600} fontWeight={900} textAnimationOut={{preset:"fade",duration:0.5}} /></track>"##);
    let mut frames = frames(&dir, p);
    let mut ink = |k| frames.render(k).unwrap().iter().step_by(4).map(|v| u64::from(*v)).sum::<u64>();
    let (full, faded) = (ink(10), ink(28));
    assert!(full > 10_000 && faded < full / 3, "{full} {faded}");
}

#[test]
fn a_shader_reads_another_item_upright_and_animates_its_params() {
    let dir = dir("layer");
    let p = project(&dir, r#"<track id="s"><shader start={0} end={1} shaderComposition={{
            source:"void main() { vec4 l = texture(u_layer, v_uv); fragColor = l.r > 0.5 ? vec4(0.0, level, v_uv.y, 1.0) : texture(u_input, v_uv); }",
            layer:"shape", params:{level:0}, paramKeyframes:{level:[{time:0,value:0,easing:"hold"},{time:0.5,value:1}]}}} /></track>
        <track id="b"><image id="shape" src="left" start={0} end={1} transform={{y:-540}} /></track>
        <track id="c"><image src="red" start={0} end={1} /></track>"#);
    let mut frames = frames(&dir, p);
    let frame = frames.render(5).unwrap();
    // The shape sits half a frame up: its white half covers the top left quarter only.
    let [r, g, b] = px(frame, 8, 4);
    assert!(r == 0 && g == 0 && b > 200, "{r} {g} {b}");
    near(px(frame, 8, 30), RED);
    near(px(frame, 56, 4), RED);
    assert_eq!(px(frames.render(20).unwrap(), 8, 4)[1], 255);
}

#[test]
fn a_mask_path_moves_between_its_keys_and_survives_a_print() {
    let dir = dir("path");
    let p = project(&dir, r#"<track id="a"><image id="i" src="red" start={0} end={1} mask={{shape:{type:"polygon",points:[[0,0],[0.25,0],[0.25,1],[0,1]]},
        path:[{time:0,points:[[0,0],[0.25,0],[0.25,1],[0,1]]},{time:1,points:[[0.75,0],[1,0],[1,1],[0.75,1]]}]}} /></track>"#);
    let printed = plastic_core::tsx::print(&p, "r");
    let again = plastic_core::tsx::apply(Some(&p), &p, printed.as_str(), &dir.0, true).unwrap();
    assert_eq!(again.ops, Vec::<String>::new());
    let Content::Image { look, .. } = &p.tracks[0].items[0].content else { unreachable!() };
    assert_eq!(look.fx.mask.as_ref().unwrap().path[1].time, Time::from_millis(1000));
    let mut frames = frames(&dir, p);
    let mut lit = |k| { let f = frames.render(k).unwrap(); [8, 32, 56].map(|x| px(f, x, 18)[0] > 100) };
    assert_eq!((lit(0), lit(15), lit(29)), ([true, false, false], [false, true, false], [false, false, true]));
}

#[test]
fn a_matte_nobody_can_see_leaves_the_layer_whole() {
    let dir = dir("matte-unseen");
    let mut p = project(&dir, r#"<track id="a"><image id="top" src="red" start={0} end={1} trackMatte={{item:"shape",mode:"luma"}} /></track>
        <track id="b"><image id="shape" src="left" start={0} end={1} /></track><track id="c"><image src="blue" start={0} end={1} /></track>"#);
    p.tracks[1].visible = false;
    let mut frames = frames(&dir, p);
    let frame = frames.render(3).unwrap();
    assert_eq!((px(frame, 8, 18), px(frame, 56, 18)), (RED, RED));
}

#[test]
fn light_trails_that_do_not_fade_still_keep_only_what_is_brighter() {
    let dir = dir("lighten");
    let p = project(&dir, r#"<track id="a"><image src="left" start={0} end={1} echo={{count:1,delay:0.2,decay:1,mode:"lighten"}}
            keyframeTracks={[{property:"x",easing:"hold",keyframes:[{time:0,value:-960},{time:0.4,value:0}]}]} /></track>"#);
    let mut frames = frames(&dir, p);
    // The black part of the earlier copy covers the white half of the picture.
    assert_eq!(px(frames.render(14).unwrap(), 8, 18), [255; 3]);
}

#[test]
fn a_secondary_window_follows_its_path() {
    let dir = dir("window-path");
    let p = project(&dir, r#"<track id="a"><image src="mix" start={0} end={1} secondary={{colorGrade:{saturation:0},window:{feather:0,
        shape:{type:"polygon",points:[[0,0],[0.25,0],[0.25,1],[0,1]]},
        path:[{time:0,points:[[0,0],[0.25,0],[0.25,1],[0,1]]},{time:1,points:[[0.75,0],[1,0],[1,1],[0.75,1]]}]}}} /></track>"#);
    let mut frames = frames(&dir, p);
    let mut dark = |k| { let f = frames.render(k).unwrap(); [8, 56].map(|x| px(f, x, 18)[0] < 150) };
    assert_eq!((dark(0), dark(29)), ([true, false], [false, true]));
}

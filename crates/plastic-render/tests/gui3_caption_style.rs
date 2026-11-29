use plastic_core::model::{CaptionStyle, Project};
use plastic_core::time::Time;
use plastic_render::caption::{CaptionInput, CaptionPainter, effective_style, effective_style_at_raster};
use plastic_render::export::Frames;
use std::sync::Arc;

fn paint(style: &CaptionStyle, w: u32, h: u32) -> (Vec<u8>, f32, f32, f32) {
    paint_at_raster(style, w, h, h)
}

fn paint_at_raster(style: &CaptionStyle, w: u32, h: u32, project_h: u32) -> (Vec<u8>, f32, f32, f32) {
    let frame = CaptionPainter::new().paint(&CaptionInput {
        text: "Landmark", words: &[], style, since_start: Time::from_millis(1000), project_height: project_h,
    }, w, h).expect("active untimed caption");
    assert!(frame.raster.rgba.as_chunks::<4>().0.iter().any(|pixel| pixel[3] > 127));
    (frame.raster.rgba.clone(), frame.x, frame.y, frame.scale)
}

#[test]
fn landmark_ignores_nonpainting_overrides_at_the_viewer_raster_size() {
    let inherited: CaptionStyle = serde_json::from_value(serde_json::json!({
        "preset":"landmark", "highlight":"#FF0000",
    })).unwrap();
    let mut explicit: CaptionStyle = serde_json::from_value(serde_json::json!({
        "preset":"landmark", "highlight":"#00FF00",
        "overrides":{"font_size":118.0_f32 * 1.08_f32,
                     "background_opacity":0.0, "background_color":"#FF0000", "text_decoration":"none"},
    })).unwrap();
    let painted = paint_at_raster(&inherited, 960, 540, 1920);
    assert!(painted == paint_at_raster(&explicit, 960, 540, 1920), "hidden background changed Landmark pixels");
    assert_eq!(effective_style_at_raster(&inherited, 960, 540, 1920),
               effective_style_at_raster(&explicit, 960, 540, 1920));
    assert!(paint(&inherited, 1080, 1920) != paint(&explicit, 1080, 1920), "portrait should use the inherited font size");
    assert_ne!(effective_style(&inherited, 1080, 1920), effective_style(&explicit, 1080, 1920));

    explicit.overrides.background_opacity = Some(1.0);
    assert!(painted != paint_at_raster(&explicit, 960, 540, 1920), "visible background did not paint");
    assert_ne!(effective_style_at_raster(&inherited, 960, 540, 1920),
               effective_style_at_raster(&explicit, 960, 540, 1920));
}

#[test]
fn rendition_inherits_the_same_style_that_comparison_reports() {
    let inherited: CaptionStyle = serde_json::from_value(serde_json::json!({
        "preset":"landmark", "highlight":"#abc",
    })).unwrap();
    let explicit: CaptionStyle = serde_json::from_value(serde_json::json!({
        "preset":"behind-subject", "highlight":"#AABBCC", "position":"center",
        "overrides":{"font_size":118.0_f32 * 1.08_f32, "font_family":"Impact",
                     "font_weight":400, "italic":false, "text_color":"#F5F04E",
                     "background_opacity":0.0, "background_color":"#FF0000", "offset_y":70.0},
    })).unwrap();
    assert_eq!(effective_style(&inherited, 320, 180), effective_style(&explicit, 320, 180));
    assert_eq!(paint(&inherited, 320, 180), paint(&explicit, 320, 180));
    assert_ne!(effective_style(&inherited, 180, 320), effective_style(&explicit, 180, 320));
    assert_ne!(paint(&inherited, 180, 320), paint(&explicit, 180, 320));
}

#[test]
fn no_subject_matte_keeps_an_active_landmark_in_front_not_past_its_segment() {
    let mut project: Project = serde_json::from_value(serde_json::json!({
        "id":"gui3-landmark", "name":"Landmark fallback",
        "canvas":{"width":320, "height":180, "fps":24, "sample_rate":48000},
        "media":{},
        "tracks":[{"id":"captions", "name":"Captions", "kind":"caption", "visible":true, "muted":false,
            "items":[{"id":"caption", "name":"Caption", "type":"caption", "text":"Landmark", "words":[],
                "start":0, "end":2822400000i64,
                "style":{"preset":"landmark", "highlight":"#FFFFFF",
                    "segments":[{"text":"Landmark", "start":0, "end":1411200000i64, "words":[]}]},
            }]}],
    })).unwrap();
    let mut frames = Frames::new(Arc::new(project.clone()), &std::env::temp_dir(), 320, 180).unwrap();
    let active = frames.render(24).unwrap().to_vec();
    let expired = frames.render(48).unwrap().to_vec();
    assert_ne!(active, expired, "active caption must be visible");
    project.tracks[0].items[0].unsupported.insert("captionComposition".into(),
        serde_json::json!({"mode":"behind-subject", "fallback":"front"}));
    frames.set_project(Arc::new(project));
    assert_eq!(frames.render(24).unwrap(), active);
    assert_eq!(frames.render(48).unwrap(), expired);
}

#[test]
fn editorial_rendition_inherits_the_same_style_that_comparison_reports() {
    let inherited: CaptionStyle = serde_json::from_value(serde_json::json!({
        "preset":"landmark-v2", "highlight":"#abc",
    })).unwrap();
    let explicit: CaptionStyle = serde_json::from_value(serde_json::json!({
        "preset":"landmark-v2", "highlight":"#AABBCC", "position":"bottom",
        "overrides":{"font_size":58.0_f32 * (180.0 / 1080.0), "font_family":"Anton",
                     "font_weight":600, "italic":false, "text_color":"#f7f4ef",
                     "background_opacity":0.96, "background_color":"#191a1d", "offset_y":23.4},
    })).unwrap();
    assert_eq!(effective_style(&inherited, 320, 180), effective_style(&explicit, 320, 180));
    assert_eq!(paint(&inherited, 320, 180), paint(&explicit, 320, 180));
    // Keep the authored height when the rendition changes aspect. Otherwise
    // the portrait size floor and safe lane make these styles paint alike.
    assert_ne!(effective_style_at_raster(&inherited, 180, 320, 180),
               effective_style_at_raster(&explicit, 180, 320, 180));
    assert_ne!(paint_at_raster(&inherited, 180, 320, 180), paint_at_raster(&explicit, 180, 320, 180));
    let distinct = CaptionStyle { preset: "behind-subject-v2".into(), ..inherited.clone() };
    assert_ne!(paint(&inherited, 320, 180), paint(&distinct, 320, 180));
}

use super::*;
use plastic_core::model::Canvas;
use plastic_render::export::Frames;
use serde_json::json;
use std::sync::Arc;

pub(crate) struct Scratch(std::path::PathBuf);

impl Scratch {
    pub(crate) fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("u1-inspector-{}-{id}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        Self(dir)
    }

    pub(crate) fn path(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_dir_all(&self.0) {
            eprintln!("could not remove {}: {error}", self.0.display());
        }
    }
}

pub(crate) fn fixture(tracks: serde_json::Value, media: serde_json::Value) -> Project {
    serde_json::from_value(json!({
        "id": "inspector", "name": "Inspector test",
        "canvas": Canvas { width: 96, height: 54, fps: 30, sample_rate: 48000 },
        "media": media,
        "tracks": tracks,
    })).unwrap()
}

pub(crate) fn frame(scratch: &Scratch, project: &Project, index: u64) -> Vec<u8> {
    let mut renderer = Frames::new(Arc::new(project.clone()), scratch.path(), 96, 54).unwrap();
    renderer.render(index).unwrap().to_vec()
}

#[test]
fn u1_inspector_paste_grade_replaces_the_destination_look_only() {
    let scratch = Scratch::new();
    image::RgbImage::from_pixel(96, 54, image::Rgb([67, 91, 115]))
        .save(scratch.path().join("plate.png")).unwrap();
    let mut source = Look::default();
    source.color.sliders = Some(plastic_core::color::Sliders {
        exposure: 0.75, temperature: 21., ..Default::default()
    });
    source.color.wheels = Some(Grade {
        offset: plastic_core::model::Rgb::new(0.15, 0., 0.),
        lift: Default::default(), gamma: Default::default(), gain: Default::default(), saturation: 1.0,
    });
    let mut destination = Look::default();
    destination.transform.x = 60.;
    destination.color.wheels = source.color.wheels;
    destination.color.wheels.as_mut().unwrap().offset.y = Some(-0.3);
    destination.color.curves = Some(plastic_core::color::Curves {
        master: vec![[0., 0.], [0.5, 0.15], [1., 1.]], ..Default::default()
    });
    let clip = |id, start: i64, look: &Look| json!({
        "id": id, "name": id, "type": "image", "media": "plate",
        "start": Time::from_millis(start), "end": Time::from_millis(start + 1000), "look": look
    });
    let mut project = fixture(json!([
        {"id":"pics","name":"Pictures","kind":"video","visible":true,"muted":false,
         "items":[clip("source", 0, &source), clip("destination", 1000, &destination)]},
        {"id":"locked","name":"Locked","kind":"video","visible":false,"muted":false,"locked":true,
         "items":[clip("locked-destination", 0, &destination)]}
    ]), json!({"plate":{"name":"Plate","type":"image","path":"plate.png","width":96,"height":54}}));
    let base = project.clone();
    base.save(scratch.path()).unwrap();
    let (_, revision) = Project::load_revision(scratch.path()).unwrap();
    project.tracks[0].items[0].name = "Unsaved source rename".into();
    let dirty = project.clone();
    let dry = frame(&scratch, &project, 45);
    let reference = frame(&scratch, &project, 15);
    let grade = GradeClipboard::from_look(look_of(&project.tracks[0].items[0]).unwrap());
    assert!(prepare_project_edit(&project, &grade.replace(&project.tracks[1].items[0]).unwrap()).is_err());
    let op = grade.replace(&project.tracks[0].items[1]).unwrap();
    let mut next = prepare_project_edit(&project, &op).unwrap();
    let mut selected = Some("destination".into());
    next.selected.clone_from(&selected);
    let (mut history, mut future) = (Vec::new(), Vec::new());
    assert!(commit_project_edit(&mut project, &mut selected, &mut history, &mut future, next));
    let pasted = project.clone();
    destination.color = source.color;
    let expected = clip("destination", 1000, &destination);
    assert_eq!(project.tracks[0].items[1], serde_json::from_value(expected).unwrap());
    assert_eq!(project.tracks[0].items[0], dirty.tracks[0].items[0]);
    assert_eq!(project.tracks[1], base.tracks[1]);
    let painted = frame(&scratch, &project, 45);
    let pixel = (27 * 96 + 48) * 4;
    assert_eq!(painted[pixel..pixel + 4], reference[pixel..pixel + 4]);
    assert_ne!(painted[pixel..pixel + 4], dry[pixel..pixel + 4]);
    assert!(commit_history(&mut project, &mut selected, &mut history, &mut future));
    assert_eq!(project, dirty);
    assert_eq!(frame(&scratch, &project, 45), dry);
    assert!(commit_history(&mut project, &mut selected, &mut future, &mut history));
    assert_eq!(project, pasted);
    assert_eq!(frame(&scratch, &project, 45), painted);
    assert_eq!(Project::load(scratch.path()).unwrap(), base, "paste must not save");
    assert!(save_valid_project_if_revision(&project, scratch.path(), &revision).unwrap());
    assert_eq!(Project::load(scratch.path()).unwrap(), pasted);
    assert!(GradeClipboard::from_look(look_of(&project.tracks[0].items[1]).unwrap())
        .replace(&project.tracks[0].items[1]).is_none());
}

const SWAP_CUBE: &str = "LUT_3D_SIZE 2\n0 0 0\n0 0 1\n0 1 0\n0 1 1\n1 0 0\n1 0 1\n1 1 0\n1 1 1\n";

#[test]
fn u1_inspector_custom_lut_is_project_scoped_in_the_grade_clipboard() {
    let source = Scratch::new();
    let destination = Scratch::new();
    let lut = plastic_core::color::parse_cube(SWAP_CUBE).unwrap();
    let grade = GradeClipboard::from_look(&Look {
        color: ColorWork {
            sliders: Some(plastic_core::color::Sliders { exposure: 0.5, ..Default::default() }),
            lut: Some(lut),
            ..Default::default()
        },
        ..Look::default()
    });
    let copied = CopiedGrade { project: source.path().to_owned(), grade };
    assert!(copied.for_project(source.path()).color.lut.is_some());
    let other = copied.for_project(destination.path());
    assert!(other.color.lut.is_none(), "do not paste a project-scoped custom LUT into another project");
    assert_eq!(other.color.sliders, copied.grade.color.sliders);
}

#[test]
fn u1_inspector_colour_clip_actions_require_a_single_selection() {
    let project = fixture(json!([{
        "id":"images","name":"Images","kind":"video","visible":true,"muted":false,
        "items":[{"id":"still","name":"Still","type":"image","media":"gray","start":0,
            "end":Time::from_millis(1000),"look":Look::default()}]
    }]), json!({"gray":{"name":"Gray","type":"image","path":"gray.png","width":96,"height":54}}));
    let item = &project.tracks[0].items[0];
    assert!(single_inspector_target(None, 0).is_none());
    assert_eq!(single_inspector_target(Some(item), 1).map(|item| item.id.as_str()), Some("still"));
    assert!(single_inspector_target(Some(item), 2).is_none());
}

#[test]
fn grade_paste_and_reset_cover_every_selected_unlocked_clip() {
    use crate::fx_inspector::tests::{commit, project, select};
    let project = project();
    let grade = GradeClipboard { legacy: None, color: ColorWork {
        sliders: Some(plastic_core::color::Sliders { exposure: 0.5, ..Default::default() }), ..Default::default()
    } };
    let all = select(&["a", "b", "img", "locked"]);
    let pasted = commit(&project, &grade_edit(&project, &all, "a", &grade));
    assert!(pasted.tracks[0].items.iter().all(|item| GradeClipboard::from_look(look_of(item).unwrap()) == grade));
    assert_eq!(pasted.tracks[1], project.tracks[1]);
    let reset = commit(&pasted, &grade_edit(&pasted, &all, "a", &GradeClipboard::default()));
    assert_eq!(reset, project);
}

#[test]
fn u1_inspector_caption_reset_repaints_the_chosen_preset() {
    let scratch = Scratch::new();
    let caption = json!({
        "id":"caption","name":"Caption","type":"caption","start":0,"end":2 * 705_600_000i64,
        "text":"one two","words":[],
        "style":{"preset":"subtitle","highlight":"","segments":[],
                 "overrides":{"source_segment_ids":["segment"]}}
    });
    let mut neutral = fixture(json!([{
        "id":"c","name":"Captions","kind":"caption","visible":true,"muted":false,"items":[caption]
    }]), json!({}));
    let expected = frame(&scratch, &neutral, 15);
    assert!(expected.as_chunks::<4>().0.iter().any(|px| px[0] > 100));
    let before = neutral.clone();
    ops::apply(&mut neutral, &Op::Patch { item: "caption".into(), set: json!({
        "style":{"position":"top","opacity":0.65,"highlight":"#00FF00","overrides":{
            "font_size":160,"shadow_color":"#00FF00","shadow_x":9.,"text_color":"#FF0000"
        }}
    }) }).unwrap();
    let edited_frame = frame(&scratch, &neutral, 15);
    assert_ne!(edited_frame, expected);
    let reset = caption_reset(&neutral.tracks[0].items[0]).unwrap();
    ops::apply(&mut neutral, &reset).unwrap();
    assert_eq!(neutral, before);
    assert_eq!(frame(&scratch, &neutral, 15), expected);
}

#[test]
fn u1_inspector_fade_easing_changes_audio_before_the_peak_not_after_it() {
    use plastic_media::audio::Mixer;
    use std::process::Command;

    let scratch = Scratch::new();
    let tone = scratch.path().join("tone.wav");
    assert!(Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-f", "lavfi", "-i",
        "sine=frequency=440:sample_rate=48000:duration=2"]).arg(&tone).status().unwrap().success());
    let base = fixture(json!([{
        "id":"audio","name":"Audio","kind":"audio","visible":true,"muted":false,
        "items":[{"id":"tone","name":"Tone","type":"audio","media":"tone","src_in":0,
                  "start":0,"end":Time::from_millis(2000),
                  "gain":{"volume":100,"fade_in":Time::from_millis(1000),
                          "fade_out":Time::from_millis(500),"fade_in_easing":"linear"}}]
    }]), json!({"tone":{"name":"Tone","type":"audio","path":"tone.wav","duration":Time::from_millis(2000)}}));
    let render = |project: &Project| {
        let plan = plastic_core::plan::audio_segments(project);
        let mut mixer = Mixer::new(plan, Box::new(|_| Some(tone.clone())), 48000, 0);
        let mut samples = vec![0.; 96_000 * 2];
        mixer.fill(&mut samples).unwrap();
        samples
    };
    let baseline = render(&base);
    let op = audio_fade_edit(&base.tracks[0].items[0], true, Easing::EaseIn).unwrap();
    let edited = prepare_project_edit(&base, &op).unwrap().project;
    let eased = render(&edited);
    let peak = |samples: &[f32]| samples[20_000..24_000].iter().fold(0.0f32, |a, b| a.max(b.abs()));
    assert!(peak(&baseline) > 0.01);
    assert!(peak(&eased) < peak(&baseline) * 0.5);
    assert_eq!(eased[96_000..], baseline[96_000..]);
}

#[test]
fn u1_inspector_title_format_changes_strokes_and_places_short_lines() {
    let scratch = Scratch::new();
    let project = fixture(json!([{
        "id":"v","name":"Video","kind":"video","visible":true,"muted":false,
        "items":[{"id":"title","name":"Title","type":"text","text":"abcdefghij\nxy",
                  "start":0,"end":Time::from_millis(1500),"look":Look::default(),
                  "style":{"font_size":260.,"font_family":"Inter"}}]
    }]), json!({}));
    let edit = |control| {
        let mut next = project.clone();
        let (_, set, _) = text_format(&project.tracks[0].items[0], control).unwrap();
        ops::apply(&mut next, &Op::Patch { item: "title".into(), set }).unwrap();
        frame(&scratch, &next, 15)
    };
    let regular = frame(&scratch, &project, 15);
    let white = |frame: &[u8]| frame.as_chunks::<4>().0.iter().filter(|px| px[0] > 175).count();
    assert!(white(&regular) > 60);
    assert!(white(&edit("format_bold")) > white(&regular));
    assert_ne!(edit("format_italic"), regular);
    assert!(edit("format_left").as_chunks::<4>().0.iter().enumerate().any(|(i, px)|
        i / 96 >= 30 && i % 96 < 35 && px[0] > 175), "the second line did not align left");
    let right = edit("format_right");
    assert!(!right.as_chunks::<4>().0.iter().enumerate().any(|(i, px)|
        i / 96 >= 30 && i % 96 < 35 && px[0] > 175));
    assert_ne!(right, regular);
}

#[test]
fn u1_inspector_imported_cube_changes_pixels_on_both_sides_of_the_wheels() {
    let scratch = Scratch::new();
    let external = Scratch::new();
    let cube = external.path().join("swap.cube");
    std::fs::write(&cube, SWAP_CUBE).unwrap();
    image::RgbImage::from_pixel(96, 54, image::Rgb([90; 3]))
        .save(scratch.path().join("gray.png")).unwrap();
    let look = Look {
        grade: Some(Grade { offset: plastic_core::model::Rgb::new(0.7, 0., 0.),
            lift: Default::default(), gamma: Default::default(), gain: Default::default(), saturation: 1. }),
        ..Look::default()
    };
    let base = fixture(json!([{
        "id":"photos","name":"Photos","kind":"video","visible":true,"muted":false,"items":[
            {"id":"still","name":"Still","type":"image","media":"gray","start":0,"end":Time::from_secs_ms(2.),"look":look}
        ]
    }]), json!({"gray":{"name":"Gray","type":"image","path":"gray.png","width":96,"height":54}}));
    let mut project = base.clone();
    base.save(scratch.path()).unwrap();
    let (_, revision) = Project::load_revision(scratch.path()).unwrap();
    project.name = "Unsaved project rename".into();
    let dirty = project.clone();
    let lut = import_cube(&cube).unwrap();
    assert!(matches!(lut.source, plastic_core::color::LutSource::Cube { file: None, .. }));
    let mut next = prepare_project_edit(&project, &replace_lut("still", Some(lut))).unwrap();
    let mut selected = Some("still".into());
    next.selected.clone_from(&selected);
    let (mut history, mut future) = (Vec::new(), Vec::new());
    assert!(commit_project_edit(&mut project, &mut selected, &mut history, &mut future, next));
    let imported = project.clone();
    assert!(commit_history(&mut project, &mut selected, &mut history, &mut future));
    assert_eq!(project, dirty);
    assert!(commit_history(&mut project, &mut selected, &mut future, &mut history));
    assert_eq!(project, imported);
    assert_eq!(Project::load(scratch.path()).unwrap(), base, "import must not save");
    assert!(save_valid_project_if_revision(&project, scratch.path(), &revision).unwrap());
    assert_eq!(Project::load(scratch.path()).unwrap(), imported);
    assert_eq!(std::fs::read_to_string(&cube).unwrap(), SWAP_CUBE);
    assert_eq!(std::fs::read_dir(external.path()).unwrap().count(), 1);
    std::fs::remove_file(&cube).unwrap();
    project = Project::load(scratch.path()).unwrap();
    let look_pixels = frame(&scratch, &project, 15);
    let offset = (27 * 96 + 48) * 4;
    assert!(look_pixels[offset + 2] > look_pixels[offset] + 25, "the look LUT swaps the graded red channel to blue");
    ops::apply(&mut project, &Op::Patch { item: "still".into(),
        set: nested(&["look", "color", "lut", "stage"], json!(LutStage::Input)) }).unwrap();
    let input_pixels = frame(&scratch, &project, 15);
    assert!(input_pixels[offset] > input_pixels[offset + 2] + 25, "the input LUT leaves the wheel's red lift intact");
    ops::apply(&mut project, &Op::Patch { item: "still".into(),
        set: nested(&["look", "color", "lut", "intensity"], json!(0.)) }).unwrap();
    assert_eq!(frame(&scratch, &project, 15), frame(&scratch, &base, 15));
    ops::apply(&mut project, &replace_lut("still", None)).unwrap();
    assert_eq!(project, dirty);
    std::fs::write(&cube, "LUT_3D_SIZE 2\n0 0 0\n").unwrap();
    assert!(import_cube(&cube).is_err());
}

#[test]
fn u1_inspector_title_style_batch_changes_pixels_without_copying_text_or_motion() {
    let scratch = Scratch::new();
    let title = |id: &str, start, color| json!({
        "id":id,"name":id,"type":"text","start":Time::from_secs_ms(start),"end":Time::from_secs_ms(start + 1.),
        "text":id,"look":Look::default(),"style":{"font_size":200.,"color":color,
            "animation":{"preset":"fade","time":0.,"delay":0.,"duration":0.2}}
    });
    let mut project = fixture(json!([
        {"id":"titles","name":"Titles","kind":"video","visible":true,"muted":false,"items":[
            title("source", 0., "#00ff00"), title("target", 1., "#ff0000"), title("extra", 2., "#ff0000")
        ]},
        {"id":"locked","name":"Locked titles","kind":"video","locked":true,"visible":false,"muted":false,
         "items":[title("locked-target", 1., "#ff0000")]},
        {"id":"other","name":"Other titles","kind":"video","visible":false,"muted":false,
         "items":[title("other-target", 1., "#ff0000")]}
    ]), json!({}));
    let original = project.clone();
    let before = frame(&scratch, &project, 75);
    let action = title_style_to_tracks(&project, &project.tracks[0].items[0],
        &["source".into(), "target".into(), "locked-target".into()]).unwrap();
    ops::apply(&mut project, &action).unwrap();
    assert_eq!(project.tracks[1..], original.tracks[1..]);
    let extra = &project.tracks[0].items[2];
    let Content::Text { text, style, .. } = &extra.content else { panic!("expected a title") };
    assert_eq!((extra.start, extra.end, text.as_str()), (Time::from_secs_ms(2.), Time::from_secs_ms(3.), "extra"));
    assert_eq!(style.animation.as_ref().unwrap().preset, "fade");
    let after = frame(&scratch, &project, 75);
    assert!(before.as_chunks::<4>().0.iter().any(|pixel| pixel[0] > 200 && pixel[1] < 50));
    assert!(after.as_chunks::<4>().0.iter().any(|pixel| pixel[1] > 200 && pixel[0] < 50));
}

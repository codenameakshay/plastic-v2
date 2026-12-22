use super::*;
use super::u1_inspector_color::{Scratch, fixture, frame};
use serde_json::json;

#[test]
fn u1_inspector_apply_all_updates_both_edges_and_preserves_gaps_and_locks() {
    let scratch = Scratch::new();
    for (name, rgb) in [("warm", [220, 30, 25]), ("cool", [25, 30, 220])] {
        image::RgbImage::from_pixel(96, 54, image::Rgb(rgb))
            .save(scratch.path().join(format!("{name}.png"))).unwrap();
    }
    let clip = |id, start, end, media| json!({
        "id":id,"name":id,"type":"image","media":media,"look": Look::default(),
        "start":Time::from_millis(start),"end":Time::from_millis(end)
    });
    let mut project = fixture(json!([
        {"id":"v","name":"Video","kind":"video","visible":true,"muted":false,"items":[
            clip("a", 0, 2000, "warm"), clip("b", 2000, 4000, "cool"),
            clip("c", 5000, 7000, "warm"), clip("d", 7000, 7400, "cool"),
            clip("e", 7600, 9000, "warm")
        ]},
        {"id":"l","name":"Locked","kind":"video","visible":false,"muted":false,"locked":true,
         "items":[clip("f", 0, 2000, "warm"),clip("g", 2000, 4000, "cool")]}
    ]), json!({
        "warm":{"name":"Warm","type":"image","path":"warm.png","width":96,"height":54},
        "cool":{"name":"Cool","type":"image","path":"cool.png","width":96,"height":54}
    }));
    let transition = Transition { preset: "dissolve".into(), duration: Some(Time::from_millis(900)),
        direction: None, easing: Some(Easing::Linear) };
    let cut = cut_for(&project, &project.tracks[0].items[1], true).unwrap();
    assert_eq!((&cut.outgoing.id[..], &cut.incoming.id[..]), ("a", "b"));
    let pair = Op::Batch { ops: cut.edits(Some(transition.clone())) };
    ops::apply(&mut project, &pair).unwrap();
    let requested = transition_at(&project, &project.tracks[0].items[1], true).unwrap();
    assert_eq!(requested, transition);
    let base = project.clone();
    let baseline = frame(&scratch, &base, 206);
    let after = apply_all_cuts(&project, requested);
    let mut next = prepare_project_edit(&project, &after).unwrap();
    let mut selected = Some("b".into());
    next.selected.clone_from(&selected);
    let (mut history, mut future) = (Vec::new(), Vec::new());
    assert!(commit_project_edit(&mut project, &mut selected, &mut history, &mut future, next));
    let look = |i| look_of(&project.tracks[0].items[i]).unwrap();
    assert_eq!(look(0).transition_out.as_ref(), Some(&transition));
    assert_eq!(look(1).transition_in.as_ref(), Some(&transition));
    let short = Transition { duration: Some(Time::from_millis(400)), ..transition };
    assert_eq!(look(2).transition_out.as_ref(), Some(&short));
    assert_eq!(look(3).transition_in.as_ref(), Some(&short));
    assert_eq!(look(3).transition_out, None);
    assert_eq!(look(4).transition_in, None);
    assert_eq!(project.tracks[1], base.tracks[1]);
    let painted = frame(&scratch, &project, 206);
    let center = (27 * 96 + 48) * 4;
    assert!(painted[center + 2] > baseline[center + 2]);
    assert!(painted[center] < baseline[center]);
    assert!(commit_history(&mut project, &mut selected, &mut history, &mut future));
    assert_eq!(project, base);
    assert_eq!(frame(&scratch, &project, 206), baseline);
    assert!(commit_history(&mut project, &mut selected, &mut future, &mut history));
    assert_eq!(frame(&scratch, &project, 206), painted);
}

#[test]
fn u1_inspector_apply_all_matches_bundles_cut_eligibility_and_default_duration() {
    let clip = |id, start, end, kind: &str| {
        let mut item = json!({
            "id":id,"name":id,"type":kind,"media":"plate","look":Look::default(),
            "start":Time::from_millis(start),"end":Time::from_millis(end)
        });
        // Images have no source offset; the strict item model rejects one.
        if kind != "image" {
            item["src_in"] = json!(0);
        }
        item
    };
    let track = |id, visible, items| json!({
        "id":id,"name":id,"kind":"video","visible":visible,"muted":false,"items":items
    });
    let base = fixture(json!([
        track("first", true, vec![clip("a", 0, 2000, "image"),
            clip("b", 2009, 4000, "image"), clip("c", 4010, 6000, "image")]),
        track("other", false, vec![clip("d", 0, 2000, "image"),
            clip("e", 1991, 4000, "image")])
    ]), json!({"plate":{"name":"Plate","type":"image","width":96,"height":54,"path":"plate.png"}}));
    let preset = Transition { preset: "dissolve".into(), duration: None, direction: None, easing: None };
    let applied = prepare_project_edit(&base, &apply_all_cuts(&base, preset)).unwrap().project;
    let edge = |t, i, incoming| {
        let item: &Item = &applied.tracks[t as usize].items[i as usize];
        let look = look_of(item).unwrap();
        (if incoming { &look.transition_in } else { &look.transition_out }).as_ref()
            .map(|transition| transition.duration.unwrap())
    };
    for (track, clip, incoming) in [(0, 0, false), (0, 1, true), (1, 0, false), (1, 1, true)] {
        assert_eq!(edge(track, clip, incoming), Some(Time::from_millis(500)));
    }
    assert_eq!(edge(0, 1, false), None, "a 10 ms gap is not a cut");
    assert_eq!(edge(0, 2, true), None);

    let mut video = clip("video", 2009, 4000, "video");
    video["media"] = json!("movie");
    let mut mixed = base.clone();
    mixed.tracks[0].items[1] = serde_json::from_value(video).unwrap();
    mixed.media.insert("movie".into(), serde_json::from_value(json!({
        "type":"video","name":"Movie","path":"movie.mov","width":96,"height":54,
        "duration":Time::from_millis(4000),"has_audio":false
    })).unwrap());
    let preset = Transition { preset: "mask-glitch".into(), duration: Some(Time::from_millis(220)),
        direction: None, easing: None };
    let edited = prepare_project_edit(&mixed, &apply_all_cuts(&mixed, preset.clone())).unwrap().project;
    assert_eq!(look_of(&edited.tracks[0].items[0]).unwrap().transition_out, Some(preset.clone()));
    assert_eq!(look_of(&edited.tracks[0].items[1]).unwrap().transition_in, Some(preset.clone()));
    assert_eq!(look_of(&edited.tracks[1].items[0]).unwrap().transition_out, Some(preset.clone()));
    assert_eq!(look_of(&edited.tracks[1].items[1]).unwrap().transition_in, Some(preset));
}

#[test]
fn u1_inspector_mask_glitch_applies_to_image_text_video_and_skips_locked_tracks() {
    let project = fixture(json!([
        {"id":"v","name":"Video","kind":"video","visible":true,"muted":false,"items":[
            {"id":"vid","name":"Vid","type":"video","media":"movie","src_in":0,"look":Look::default(),
                "start":0,"end":Time::from_millis(2000)},
            {"id":"img","name":"Img","type":"image","media":"plate","look":Look::default(),
                "start":Time::from_millis(2000),"end":Time::from_millis(4000)},
            {"id":"txt","name":"Txt","type":"text","text":"Hi","style":{},"look":Look::default(),
                "start":Time::from_millis(4000),"end":Time::from_millis(6000)},
            {"id":"gfx","name":"Gfx","type":"code","media":"graphic","src_in":0,"look":Look::default(),
                "start":Time::from_millis(6000),"end":Time::from_millis(8000)}
        ]},
        {"id":"l","name":"Locked","kind":"video","visible":true,"muted":false,"locked":true,"items":[
            {"id":"la","name":"LA","type":"image","media":"plate","look":Look::default(),
                "start":0,"end":Time::from_millis(2000)},
            {"id":"lb","name":"LB","type":"image","media":"plate","look":Look::default(),
                "start":Time::from_millis(2000),"end":Time::from_millis(4000)}
        ]}
    ]), json!({
        "plate":{"name":"Plate","type":"image","width":96,"height":54,"path":"plate.png"},
        "movie":{"name":"Movie","type":"video","width":96,"height":54,"path":"movie.mov","duration":Time::from_millis(4000),"has_audio":false},
        "graphic":{"name":"Graphic","type":"code","width":96,"height":54,"path":"g.tsx","source":""}
    }));
    let preset = Transition { preset: "mask-glitch".into(), duration: Some(Time::from_millis(220)),
        direction: None, easing: None };
    let edited = prepare_project_edit(&project, &apply_all_cuts(&project, preset.clone())).unwrap().project;
    let items = &edited.tracks[0].items;
    assert_eq!(look_of(&items[0]).unwrap().transition_out, Some(preset.clone()));
    assert_eq!(look_of(&items[1]).unwrap().transition_in, Some(preset.clone()));
    assert_eq!(look_of(&items[1]).unwrap().transition_out, Some(preset.clone()));
    assert_eq!(look_of(&items[2]).unwrap().transition_in, Some(preset.clone()));
    // Code items are excluded from cuts (same as all transitions), but accept a standalone transition edit.
    assert!(cut_for(&project, &project.tracks[0].items[3], true).is_none());
    let code_op = transition_edit(&project.tracks[0].items[3], true, Some(&preset));
    let code_edited = prepare_project_edit(&project, &code_op).unwrap().project;
    assert_eq!(look_of(&code_edited.tracks[0].items[3]).unwrap().transition_in, Some(preset));
    // Locked tracks are skipped by apply-all and refuse standalone edits.
    assert_eq!(edited.tracks[1], project.tracks[1]);
    assert!(cut_for(&project, &project.tracks[1].items[1], true).is_none());
    let locked_op = transition_edit(&project.tracks[1].items[1], true, None);
    assert!(prepare_project_edit(&project, &locked_op).is_err());
}

#[test]
fn u1_inspector_cut_parameters_change_both_edges_and_render() {
    let scratch = Scratch::new();
    for (name, rgb) in [("warm", [220, 30, 25]), ("cool", [25, 30, 220])] {
        image::RgbImage::from_pixel(96, 54, image::Rgb(rgb))
            .save(scratch.path().join(format!("{name}.png"))).unwrap();
    }
    let mut project = fixture(json!([{
        "id":"v","name":"Video","kind":"video","visible":true,"muted":false,"items":[
            {"id":"a","name":"Outgoing","type":"image","media":"warm","look":Look::default(),
                "start":0,"end":Time::from_millis(2000)},
            {"id":"b","name":"Incoming","type":"image","media":"cool","look":Look::default(),
                "start":Time::from_millis(2000),"end":Time::from_millis(4000)}
        ]
    }]), json!({
        "warm":{"name":"Warm","type":"image","path":"warm.png","width":96,"height":54},
        "cool":{"name":"Cool","type":"image","path":"cool.png","width":96,"height":54}
    }));
    let mut before = frame(&scratch, &project, 56);
    for (direction, easing, duration) in [("left", Easing::Linear, 500),
        ("right", Easing::Linear, 500), ("right", Easing::EaseIn, 500), ("right", Easing::EaseIn, 600)]
    {
        let transition = Transition { preset:"wipe".into(), direction: Some(direction.into()),
            easing: Some(easing), duration: Some(Time::from_millis(duration)) };
        let cut = cut_for(&project, &project.tracks[0].items[1], true).unwrap();
        let edit = Op::Batch { ops: cut.edits(Some(transition.clone())) };
        ops::apply(&mut project, &edit).unwrap();
        let items = &project.tracks[0].items;
        assert_eq!(look_of(&items[0]).unwrap().transition_out.as_ref(), Some(&transition));
        assert_eq!(look_of(&items[1]).unwrap().transition_in.as_ref(), Some(&transition));
        let after = frame(&scratch, &project, 56);
        assert_ne!(after, before, "{direction} {easing:?} {duration}");
        before = after;
    }
}

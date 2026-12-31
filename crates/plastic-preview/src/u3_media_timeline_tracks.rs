use super::*;
use plastic_core::model::{Media, MediaKind};
use plastic_core::ops;

fn fixture() -> Project {
    let mut project = crate::tests::project();
    project.media.insert("media".into(), Media {
        name: "Picture".into(), path: "picture.mp4".into(),
        kind: MediaKind::Video { duration: Time::from_millis(6000), width: 320, height: 180, has_audio: true },
    });
    project
}

#[test]
fn gap_close_moves_only_later_clips_on_the_chosen_track() {
    let mut project = crate::tests::project();
    let ms = Time::from_millis;
    let mut latter = project.tracks[0].items[0].clone();
    latter.id = "latter".into();
    latter.start = ms(4000);
    latter.end = ms(5500);
    let mut later = latter.clone();
    later.id = "later".into();
    later.start = ms(7500);
    later.end = ms(9000);
    let mut other = project.tracks[0].clone();
    other.id = "locked-other".into();
    other.items[0].id = "other".into();
    other.items[0].end = ms(9000);
    other.locked = true;
    project.tracks[0].items.extend([latter.clone(), later.clone()]);
    project.tracks.push(other.clone());
    let first = project.tracks[0].items[0].clone();
    let lane = &project.tracks[0];
    assert_eq!(gap_at(lane, ms(2000)), Some((ms(2000), ms(4000))));
    assert!(gap_at(lane, ms(4000)).is_none());
    assert!(gap_at(lane, ms(9000)).is_none());
    assert!(close_gap_op(lane, ms(3000), (ms(2100), ms(4000))).is_none());
    let op = close_gap_op(lane, ms(3000), (ms(2000), ms(4000))).unwrap();
    ops::apply(&mut project, &op).unwrap();
    latter.start = latter.start - ms(2000);
    latter.end = latter.end - ms(2000);
    later.start = later.start - ms(2000);
    later.end = later.end - ms(2000);
    assert_eq!(project.tracks[0].items, [first, latter, later]);
    assert_eq!(project.tracks[1], other);
    assert!(gap_at(&project.tracks[1], ms(10_000)).is_none());
}

#[test]
fn gap_close_ignores_empty_locked_and_sub_threshold_gaps() {
    let mut project = crate::tests::project();
    let lane = &mut project.tracks[0];
    let ms = Time::from_millis;
    lane.items[0].start = ms(9);
    assert_eq!(gap_at(lane, Time::ZERO), None);
    lane.items[0].start = ms(10);
    assert_eq!(gap_at(lane, Time::ZERO), Some((Time::ZERO, ms(10))));
    lane.locked = true;
    assert!(close_gap_op(lane, ms(5), (Time::ZERO, ms(10))).is_none());
    lane.locked = false;
    lane.items.clear();
    assert_eq!(gap_at(lane, Time::ZERO), None);
}

#[test]
fn delete_track_keeps_media_and_other_tracks_and_refuses_a_locked_track() {
    let mut project = crate::tests::project();
    let item = &project.tracks[0].items[0];
    let media = item.content.media().unwrap().to_owned();
    project.media.insert(media, Media {
        name: "Footage".into(), path: "footage.mp4".into(),
        kind: MediaKind::Video { duration: Time::from_millis(3000), width: 320, height: 180, has_audio: false },
    });
    let track = project.tracks[0].id.clone();
    ops::apply(&mut project, &Op::AddTrack {
        id: "empty".into(), name: "Empty".into(), kind: TrackKind::Audio, index: 1,
    }).unwrap();
    let empty = project.tracks[1].clone();
    let deleted = delete_track(&project, &track).unwrap();
    assert_eq!(deleted.media, project.media);
    assert_eq!(deleted.tracks, [empty]);
    assert_eq!(delete_track(&project, "empty").unwrap().tracks, [project.tracks[0].clone()]);
    project.tracks[0].locked = true;
    assert!(delete_track(&project, &track).is_none());
    assert!(delete_track(&project, "unknown").is_none());
}

#[test]
fn playhead_transition_targets_the_selected_track_and_does_not_replace_a_preset() {
    let mut project = fixture();
    let ms = Time::from_millis;
    ops::apply(&mut project, &Op::Split { item: "clip".into(), at: ms(1250) }).unwrap();
    let mut upper = project.tracks[0].clone();
    upper.id = "upper".into();
    for item in &mut upper.items {
        item.id = format!("upper-{}", item.id);
        item.start = item.start + ms(50);
        item.end = item.end + ms(50);
    }
    project.tracks.insert(0, upper.clone());
    let selected = ["clip".into()];
    assert!(transition_at_playhead(&project, ms(800), ms(100), &selected).is_none());
    let (focus, op) = transition_at_playhead(&project, ms(1300), ms(100), &selected).unwrap();
    assert_eq!(focus, project.tracks[1].items[1].id);
    ops::apply(&mut project, &op.unwrap()).unwrap();
    assert_eq!(project.tracks[0], upper);
    let look = |idx: usize| crate::panels::look_of(&project.tracks[1].items[idx]).unwrap();
    let left = look(0).transition_out.as_ref().unwrap();
    assert_eq!(Some(left), look(1).transition_in.as_ref());
    assert_eq!(left.preset, "dissolve");
    assert_eq!(left.duration, Some(ms(600)));
    assert_eq!(transition_at_playhead(&project, ms(1300), ms(100), &selected).unwrap(), (focus, None));
}

#[test]
fn deleting_a_bound_track_frees_only_its_layout_slot() {
    use plastic_core::layout::{Binding, Frame, Preset, Slot};
    use plastic_core::model::Content;
    let mut project = crate::tests::project();
    let video = project.tracks[0].id.clone();
    for (id, kind) in [("kept", TrackKind::Video), ("layout", TrackKind::Layout)] {
        ops::apply(&mut project, &Op::AddTrack { id: id.into(), name: id.into(), kind, index: usize::MAX }).unwrap();
    }
    let kept = Binding { slot_index: 1, track_id: "kept".into() };
    project.tracks[2].items.push(Item {
        id: "layout-switch".into(), name: "Layout".into(), start: Time::ZERO,
        end: Time::from_millis(2000), hidden: false, z_index: 0., unsupported: Default::default(),
        content: Content::LayoutSwitch {
            preset: Preset::SplitHorizontal,
            slots: vec![Binding { slot_index: 0, track_id: video.clone() }, kept.clone()],
        },
    });
    let deleted = delete_track(&project, &video).unwrap();
    let Content::LayoutSwitch { slots, .. } = &deleted.tracks[1].items[0].content else { panic!("expected layout"); };
    assert_eq!(*slots, [kept]);
    let frame = Frame::at(&deleted, Time::ZERO);
    assert_eq!(frame.slot(&video), None);
    assert_eq!(frame.slot("kept"), Some(Slot([0.5, 0., 0.5, 1.])));
    project.tracks[2].locked = true;
    assert!(delete_track(&project, &video).is_none());
}

#[test]
fn transition_accepts_loaded_clips_out_of_order_and_caps_to_the_shorter_clip() {
    let mut project = fixture();
    let ms = Time::from_millis;
    ops::apply(&mut project, &Op::Split { item: "clip".into(), at: ms(1750) }).unwrap();
    project.tracks[0].items.reverse();
    let (focus, op) = transition_at_playhead(&project, ms(1750), ms(10), &[]).unwrap();
    assert_eq!(focus, "clip~2");
    ops::apply(&mut project, &op.unwrap()).unwrap();
    let items = &project.tracks[0].items;
    let left = crate::panels::look_of(&items[0]).unwrap().transition_out.as_ref().unwrap();
    assert_eq!(left.duration, Some(ms(250)));
    assert_eq!(crate::panels::look_of(&items[1]).unwrap().transition_in.as_ref(), Some(left));
    assert_eq!(transition_at_playhead(&project, ms(1750), ms(10), &[]), Some((focus, None)));
}

#[test]
fn transition_needs_a_cut_and_reopens_an_outgoing_only_preset() {
    let mut project = fixture();
    let ms = Time::from_millis;
    let first = project.tracks[0].items[0].clone();
    let mut second = first.clone();
    second.id = "second".into();
    second.start = ms(2050);
    second.end = ms(4000);
    project.tracks[0].items.push(second);
    for at in [Time::ZERO, ms(2000), ms(2025), ms(2050), ms(4000)] {
        assert!(transition_at_playhead(&project, at, ms(100), &[]).is_none(), "{at:?}");
    }
    ops::apply(&mut project, &Op::Move { item: "second".into(), start: ms(2000), to_track: None }).unwrap();
    ops::apply(&mut project, &Op::Patch {
        item: first.id.clone(),
        set: serde_json::json!({"look": {"transition_out": {"preset": "wipe", "duration": ms(300)}}}),
    }).unwrap();
    assert_eq!(transition_at_playhead(&project, ms(2000), ms(100), &[]), Some((first.id, None)));
    project.tracks.clear();
    assert!(transition_at_playhead(&project, Time::ZERO, ms(100), &[]).is_none());
}

#[test]
fn playhead_transition_does_not_offer_a_dissolve_into_a_code_clip() {
    use plastic_core::model::{Content, Look};
    let mut project = fixture();
    let mut code = project.tracks[0].items[0].clone();
    code.id = "graphics".into();
    code.start = Time::from_millis(2000);
    code.end = Time::from_millis(4000);
    code.content = Content::Code { media: "graphics".into(), src_in: Time::ZERO, look: Look::default() };
    project.tracks[0].items.push(code);
    assert!(transition_at_playhead(&project, Time::from_millis(2000), Time::from_millis(10), &[]).is_none());
}

#[test]
fn timeline_actions_save_and_restore_exact_projects_after_an_unsaved_edit() -> anyhow::Result<()> {
    use crate::{HistoryState, UndoSteps, commit_history, commit_project_edit, prepare_project_edit, save_valid_project_if_revision};
    use crate::timeline::clip_edits::{detach_op, mute_op};
    use plastic_core::model::Gain;
    use std::{path::PathBuf, time::SystemTime};

    struct Scratch(PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            if let Err(error) = std::fs::remove_dir_all(&self.0) {
                eprintln!("Could not clean {}: {error}", self.0.display());
            }
        }
    }

    let nonce = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH)?.as_nanos();
    let path = std::env::temp_dir().join(format!("plastic-u3-history-{}-{nonce}", std::process::id()));
    std::fs::create_dir(&path)?;
    let dir = Scratch(path);
    let mut disk = fixture();
    ops::apply(&mut disk, &Op::Patch {
        item: "clip".into(), set: serde_json::json!({"audio": Gain::UNITY}),
    })?;
    let ms = Time::from_millis;
    ops::apply(&mut disk, &Op::Split { item: "clip".into(), at: ms(1000) })?;
    let gap = (ms(1000), ms(2000));
    ops::apply(&mut disk, &Op::Move { item: "clip~2".into(), start: gap.1, to_track: None })?;
    disk.save(&dir.0)?;

    let mut working = disk.clone();
    let mut selected = Some("clip".to_owned());
    let ids = ["clip".into()];
    let mut history = UndoSteps::default();
    let mut future = UndoSteps::default();
    let save = |expected: &Project| -> anyhow::Result<()> {
        let (_, revision) = Project::load_revision(&dir.0)?;
        assert!(save_valid_project_if_revision(expected, &dir.0, &revision)?);
        assert_eq!(Project::load_revision(&dir.0)?.0, *expected);
        Ok(())
    };
    for step in ["rename", "mute", "unmute", "detach", "gap", "transition", "delete", "delete-last"] {
        let before = working.clone();
        let op = match step {
            "rename" => Some(Op::Patch { item: "clip~2".into(), set: serde_json::json!({"name": "Unsaved title"}) }),
            "mute" | "unmute" => mute_op(&working, &ids),
            "detach" => detach_op(&working, &ids),
            "gap" => close_gap_op(&working.tracks[0], ms(1500), gap),
            "transition" => transition_at_playhead(&working, gap.0, ms(10), &ids).and_then(|(_, op)| op),
            "delete" | "delete-last" => None,
            _ => unreachable!(),
        };
        let next = if matches!(step, "delete" | "delete-last") {
            let id = if step == "delete" { "video" } else { "video-audio" };
            HistoryState { project: delete_track(&working, id).unwrap(), selected: selected.clone() }
        } else {
            let mut next = prepare_project_edit(&working, &op.unwrap())?;
            next.selected.clone_from(&selected);
            next
        };
        assert!(commit_project_edit(&mut working, &mut selected, &mut history, &mut future, next));
        let after = working.clone();
        assert_eq!(Project::load_revision(&dir.0)?.0, disk, "{step} wrote before save");
        if let Some((row, index)) = ops::find(&after, "clip~2") {
            assert_eq!(after.tracks[row].items[index].name, "Unsaved title", "{step} lost the rename");
        }
        // The first timeline edit must also save the earlier, unsaved rename.
        if step != "rename" {
            save(&working)?;
        }
        assert!(commit_history(&mut working, &mut selected, &mut history, &mut future));
        assert_eq!(working, before, "{step} did not restore the prior unsaved state");
        if step != "rename" {
            save(&working)?;
        }
        assert!(commit_history(&mut working, &mut selected, &mut future, &mut history));
        assert_eq!(working, after, "{step} did not restore the edited state");
        if step != "rename" {
            save(&working)?;
            disk = after;
        }
    }
    assert!(disk.tracks.is_empty());
    assert_eq!(plastic_core::plan::frame_count(&disk), 0);
    Ok(())
}

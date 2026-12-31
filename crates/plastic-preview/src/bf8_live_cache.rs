use super::*;
use plastic_core::{history, model::{Content, Easing, Look, Transition}, time::Time};
use serde_json::json;
use std::path::Path;

const FPS: u32 = 60;
const GAP: u64 = 13_918;
const GAP_END: f64 = 231.980405;
const OLD_END: f64 = 231.966267;

fn time(seconds: f64) -> Time {
    Time::try_from_secs(seconds).unwrap()
}

fn fixture(dir: &Path) -> Result<Project> {
    let video = dir.join("camera.mp4");
    let status = std::process::Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-f", "lavfi", "-i", "color=c=lime:s=64x36:r=60:d=2",
            "-c:v", "libx264", "-threads", "1", "-pix_fmt", "yuv420p"])
        .arg(&video)
        .status()?;
    anyhow::ensure!(status.success(), "write synthetic camera");
    let dir = dir.join("bf8.plastic");
    let project: Project = serde_json::from_value(json!({
        "id":"bf8", "name":"Frame gap",
        "canvas":{"width":960,"height":540,"fps":FPS,"sample_rate":48000},
        "media":{"camera":{"name":"Camera","path":video,"type":"video",
            "width":64,"height":36,"duration":"2s","has_audio":false}},
        "tracks":[{"id":"camera","name":"Camera","kind":"video","visible":true,"muted":false,"items":[
            {"id":"before","name":"Before","type":"video","media":"camera",
                "start":time(231.5),"end":time(OLD_END),"src_in":time(0.551633),
                "speed":{"rate":1.,"source_end":time(1.0179)},"look":Look::default()},
            {"id":"after","name":"After","type":"video","media":"camera",
                "start":time(GAP_END),"end":time(233.),"src_in":0,"look":Look::default()}
        ]}]
    }))?;
    project.save_new(&dir)?;
    Ok(project)
}

fn extend(project: &Project) -> Project {
    let mut edited = project.clone();
    let item = &mut edited.tracks[0].items[0];
    item.end = time(GAP_END);
    let Content::Video { speed, .. } = &mut item.content else { unreachable!() };
    speed.source_end = Some(time(1.032));
    edited
}

fn green(bgra: &[u8]) -> bool {
    let pixel = center(bgra);
    pixel[1] > 180 && pixel[0] < 40 && pixel[2] < 40
}

fn center(bgra: &[u8]) -> &[u8] {
    &bgra[(270 * 960 + 480) * 4..][..4]
}

fn warm(ahead: &SharedAhead, frame: u64) -> Result<Vec<u8>> {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(pixels) = ahead.lock().unwrap().cache.get(&frame) {
            return Ok(pixels.clone());
        }
        anyhow::ensure!(Instant::now() < deadline, "no lookahead pixels for frame {frame}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn bf8_chat_apply_repaints_a_warm_subframe_gap_before_the_turn_ends() -> Result<()> {
    let scratch = PreviewCache::new(true)?;
    let saved = fixture(&scratch.path)?;
    let dir = scratch.path.join("bf8.plastic");
    let (mut app, _) = app::AppFiles::open(&dir)?;
    let (requests, projects, results, _, ahead, _worker) =
        spawn_renderer(dir.clone(), saved.clone(), PreviewCache::new(true)?);
    ahead.lock().unwrap().window = PAUSED_AHEAD;
    request_seek(&ahead, &requests, RenderRequest { frame: GAP - 1, generation: 1 }, true);
    let before = results.recv_timeout(Duration::from_secs(10))?.map_err(|e| anyhow::anyhow!(e.message))?;
    assert!(green(&before.bgra), "camera must be visible just before the gap");
    assert!(!green(&warm(&ahead, GAP)?), "expected an empty cached frame in the gap");
    let expected = extend(&saved);
    let source = history::print_source(&dir, &expected, &app.revision)?;
    let applied = plastic_core::tsx::apply(None, &saved, source.as_str(), &dir, false)?;
    assert!(applied.conflicts.is_empty(), "{:?}", applied.conflicts);
    let edited = applied.project;
    assert_eq!(edited.tracks, expected.tracks);
    assert!(edited.tracks[0].items[0].end - saved.tracks[0].items[0].end < Time::of_frame(1, FPS));
    assert!(history::save_timeline_if_revision_as(&edited, &dir, "extend the camera", &app.revision, Some("chat:bf8"))?);
    // The turn is still active: no Chat completion snapshot was delivered.
    // A live look forces the same reload that a normal render tick polls.
    if let Some(reloaded) = read_picture_revision(&mut app, PictureDiskCheck::BeforeReply)? {
        submit_picture_revision(&ahead, &projects, Arc::new(reloaded), GAP - 1, 2)?;
    }
    let pixels = warm(&ahead, GAP)?;
    assert!(green(&pixels), "live renderer still shows the pre-apply camera gap while Chat is active");
    let mut saved_frames = Frames::new(Arc::new(Project::load(&dir)?), &dir, 960, 540)?;
    assert_eq!(center(&pixels), center(&to_bgra(saved_frames.render(GAP)?)));
    Ok(())
}

#[test]
fn bf8_shrink_move_and_delete_clear_old_pixels_and_keep_unaffected_frames() -> Result<()> {
    const ANCHOR: u64 = 13_884;
    const MOVED_INTO: u64 = 13_888;
    const STABLE: u64 = GAP + 2;

    let scratch = PreviewCache::new(true)?;
    let base = fixture(&scratch.path)?;
    let extended = extend(&base);
    let (requests, projects, results, _, ahead, _worker) =
        spawn_renderer(scratch.path.join("bf8.plastic"), extended.clone(), PreviewCache::new(true)?);
    ahead.lock().unwrap().window = AHEAD;
    request_seek(&ahead, &requests, RenderRequest { frame: ANCHOR, generation: 1 }, true);
    results.recv_timeout(Duration::from_secs(10))?.map_err(|e| anyhow::anyhow!(e.message))?;
    let stable = warm(&ahead, STABLE)?;
    assert!(green(&stable));
    assert!(green(&warm(&ahead, GAP)?));
    assert!(!green(&warm(&ahead, MOVED_INTO)?));

    let mut moved = base.clone();
    let item = &mut moved.tracks[0].items[0];
    item.start = item.start - time(0.05);
    item.end = item.end - time(0.05);
    let mut deleted = moved.clone();
    deleted.tracks[0].items.remove(0);
    for (step, (project, gap, old_edge, moved_into)) in [
        (base, false, true, false),
        (moved, false, false, true),
        (deleted, false, false, false),
    ].into_iter().enumerate() {
        // Disable new prefetch while inspecting preservation. A cache flush
        // cannot pass by rerendering the unaffected frame before the assertion.
        ahead.lock().unwrap().window = 0;
        submit_picture_revision(&ahead, &projects, Arc::new(project), ANCHOR, 2 + step as u64)?;
        {
            let mut a = ahead.lock().unwrap();
            assert_eq!(a.cache.get(&STABLE), Some(&stable), "step {step} discarded an unaffected picture");
            a.window = AHEAD;
        }
        for (frame, expected) in [(GAP, gap), (GAP - 1, old_edge), (MOVED_INTO, moved_into)] {
            let pixels = warm(&ahead, frame)?;
            assert_eq!(green(&pixels), expected, "step {step}, frame {frame}, center {:?}", center(&pixels));
        }
    }
    Ok(())
}

#[test]
fn bf8_undo_and_redo_repaint_a_warm_gap_in_both_directions() -> Result<()> {
    let scratch = PreviewCache::new(true)?;
    let mut project = fixture(&scratch.path)?;
    let (requests, projects, results, _, ahead, _worker) =
        spawn_renderer(scratch.path.join("bf8.plastic"), project.clone(), PreviewCache::new(true)?);
    ahead.lock().unwrap().window = PAUSED_AHEAD;
    request_seek(&ahead, &requests, RenderRequest { frame: GAP - 1, generation: 1 }, true);
    results.recv_timeout(Duration::from_secs(10))?.map_err(|e| anyhow::anyhow!(e.message))?;
    let stable = warm(&ahead, GAP + 2)?;
    assert!(!green(&warm(&ahead, GAP)?));
    let (mut selected, mut history, mut future) = (None, UndoSteps::default(), UndoSteps::default());
    let next = HistoryState { project: extend(&project), selected: None };
    assert!(commit_project_edit(&mut project, &mut selected, &mut history, &mut future, next));
    for (generation, visible) in [(2, true), (3, false), (4, true)] {
        if generation == 3 {
            assert!(commit_history(&mut project, &mut selected, &mut history, &mut future));
        } else if generation == 4 {
            assert!(commit_history(&mut project, &mut selected, &mut future, &mut history));
        }
        ahead.lock().unwrap().window = 0;
        submit_picture_revision(&ahead, &projects, Arc::new(project.clone()), GAP - 1, generation)?;
        {
            let mut a = ahead.lock().unwrap();
            assert_eq!(a.cache.get(&(GAP + 2)), Some(&stable), "history discarded an unaffected picture");
            a.window = PAUSED_AHEAD;
        }
        assert_eq!(green(&warm(&ahead, GAP)?), visible, "history generation {generation}");
    }
    Ok(())
}

#[test]
fn bf8_edit_invalidates_the_neighbors_preroll_before_the_changed_clip() -> Result<()> {
    const PREROLL: u64 = 13_889;
    let scratch = PreviewCache::new(true)?;
    let mut saved = fixture(&scratch.path)?;
    let dissolve = Transition { preset: "dissolve".into(), duration: Some(time(0.75)),
        direction: None, easing: Some(Easing::Linear) };
    let [before, after] = saved.tracks[0].items.as_mut_slice() else { unreachable!() };
    let Content::Video { look, .. } = &mut before.content else { unreachable!() };
    look.transition_out = Some(dissolve.clone());
    let Content::Video { look, .. } = &mut after.content else { unreachable!() };
    look.transition_in = Some(dissolve);
    assert!(Time::of_frame(PREROLL, FPS) < before.start);
    let (requests, projects, results, _, ahead, _worker) =
        spawn_renderer(scratch.path.join("bf8.plastic"), saved.clone(), PreviewCache::new(true)?);
    ahead.lock().unwrap().window = PAUSED_AHEAD;
    request_seek(&ahead, &requests, RenderRequest { frame: PREROLL - 1, generation: 1 }, true);
    results.recv_timeout(Duration::from_secs(10))?.map_err(|e| anyhow::anyhow!(e.message))?;
    assert_eq!(center(&warm(&ahead, PREROLL)?)[1], 0);
    submit_picture_revision(&ahead, &projects, Arc::new(extend(&saved)), PREROLL - 1, 2)?;
    assert!(center(&warm(&ahead, PREROLL)?)[1] > 35, "neighbor's pre-roll remained black");
    Ok(())
}

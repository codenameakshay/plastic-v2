//! Work that starts from what a picture shows: cut-outs, faces, tracked points, a new frame shape around the
//! subject, and colour measured from a frame. All of it saves normal settings, so undo and later changes work.
use super::*;
use crate::fx_inspector::{self, Root};
use plastic_core::fx::{Pin, PointRef};
use plastic_core::model::{Content, Item};
use plastic_core::time::Time;
use std::collections::BTreeSet;
use std::ffi::OsString;

pub(super) fn call(remote: &Arc<Remote>, method: &str, params: &Value) -> Option<Result<Value>> {
    Some(match method {
        "subject.cutout" => cutout(remote, params),
        "subject.faces" => faces(remote, params),
        "subject.track" => track(remote, params),
        "subject.reframe" => reframe(remote, params),
        "subject.auto_colour" => auto_colour(remote, params),
        "subject.match_look" => match_look(remote, params),
        _ => return None,
    })
}

fn args(list: &[&str]) -> Vec<OsString> { list.iter().map(OsString::from).collect() }

/// The clip that the panel shows, on an unlocked track.
fn shown_clip(project: &Project, params: &Value) -> Result<Item> {
    let (_, primary) = inspector::items_param(params);
    let id = primary.context("Select a clip first.")?;
    let (track, item) = inspector::find_item(project, &id).context("That clip is no longer in the project.")?;
    anyhow::ensure!(!project.tracks[track].locked, "This track is locked. Unlock it first.");
    Ok(item.clone())
}

fn cutout(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let item = shown_clip(&session.project().0, params)?;
    let Content::Video { look, speed, .. } = &item.content else { anyhow::bail!("Select a video clip.") };
    anyhow::ensure!(look.matte.is_none(), "This clip already has a cutout.");
    anyhow::ensure!(!speed.reverse, "Turn Reverse off first. A reversed clip cannot be cut out.");
    let subject = match params["subject"].as_str() { Some("person") => "person", Some("object") => "object", _ => anyhow::bail!("Choose a person or an object.") };
    let copy = params["copy"] == true;
    let dir = session.dir.clone();
    jobs::start(remote, "subject", "Cutting out the subject", Some(&session), move |handle| {
        handle.progress(None, "Finding the subject in every frame");
        let mut command = args(&["cutout"]);
        command.push(dir.into());
        command.extend(args(&["--subject", subject]));
        if !copy { command.push("--in-place".into()); }
        command.extend(args(&["--", &item.id]));
        handle.plastic(&command)
    })
}

/// The files of the videos that a change of `primary` or its selection reaches, each once.
fn sources(project: &Project, dir: &std::path::Path, selection: &BTreeSet<String>, primary: &str) -> BTreeSet<PathBuf> {
    fx_inspector::targets(project, selection, primary).filter_map(|item| bf22_stabilize::source_of(project, dir, item)).collect()
}

pub(super) fn faces_ready(project: &Project, dir: &std::path::Path, selection: &BTreeSet<String>, primary: &str) -> bool {
    sources(project, dir, selection, primary).iter().all(|source| plastic_media::tracking::load_faces(dir, source).is_ok())
}

/// Finds the faces, then switches Face blur on.
fn faces(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let (project, _) = session.project();
    let item = shown_clip(&project, params)?;
    let (selection, _) = inspector::items_param(params);
    let files = sources(&project, &session.dir, &selection, &item.id);
    anyhow::ensure!(!files.is_empty(), "Select a video clip.");
    anyhow::ensure!(files.iter().all(|file| file.is_file()), "This clip's source file is missing.");
    let shared = session.clone();
    jobs::start(remote, "subject", "Finding faces", Some(&session), move |handle| {
        let (mut found, count) = (0, files.len());
        for (n, file) in files.iter().enumerate() {
            let faces = plastic_media::tracking::track_faces(&shared.dir, file, false, &handle.cancel, report(handle, n, count, "Finding faces"))?;
            found += faces.frames_with_faces();
        }
        anyhow::ensure!(found > 0, "Your Mac found no faces in this clip.");
        handle.edit(&shared, "Face blur", |project| {
            let on = fx_inspector::default_effect(project, "faceBlur");
            let op = fx_inspector::effect_map(project, &selection, &item.id, Root::Look, "faceBlur", |now| fx_inspector::toggle(now, Some(&on)));
            prepare_project_edit(project, &op).map(|state| (state.project, state.selected))
        })
    })
}

/// Reports a pass over a file's frames, at most once per percent.
fn report<'a>(handle: &'a jobs::Handle, part: usize, parts: usize, what: &'a str) -> impl FnMut(usize, usize) + 'a {
    let mut last = usize::MAX;
    move |done, total| {
        let percent = done * 100 / total.max(1);
        if std::mem::replace(&mut last, percent) != percent {
            handle.progress(Some((part as f64 + percent as f64 / 100.) / parts as f64), &format!("{what}: {done} of {total} frames"));
        }
    }
}

/// The offset in design pixels from the canvas centre of a point given as fractions of the canvas.
fn design_point(project: &Project, [x, y]: [f64; 2]) -> [f64; 2] {
    let (width, height) = (f64::from(project.canvas.width), f64::from(project.canvas.height.max(1)));
    [(x - 0.5) * width * 1080. / height, (y - 0.5) * 1080.]
}

/// Where the corners of the source land: its origin, and the way along its width and its height.
fn axes(project: &Project, clip: &Item, local: Time) -> Option<[[f64; 2]; 3]> {
    let place = |point| plastic_core::pin::place(project, clip, local, None, point);
    let (o, x, y) = (place([0., 0.])?, place([1., 0.])?, place([0., 1.])?);
    Some([o, [x[0] - o[0], x[1] - o[1]], [y[0] - o[0], y[1] - o[1]]])
}

/// The point of the source that the canvas shows at `at`, by turning `pin::place` around.
fn source_point(project: &Project, clip: &Item, local: Time, at: [f64; 2]) -> Option<[f64; 2]> {
    let [o, x, y] = axes(project, clip, local)?;
    let at = design_point(project, at);
    let (dx, dy) = (at[0] - o[0], at[1] - o[1]);
    let det = x[0] * y[1] - x[1] * y[0];
    (det.abs() > 1e-9).then(|| [(dx * y[1] - dy * y[0]) / det, (dy * x[0] - dx * x[1]) / det])
}

/// How much of the canvas width the clip's picture covers, so the phone can draw the tracked area at its size.
pub(super) fn width_on_canvas(project: &Project, clip: &Item, at: Time) -> Option<f64> {
    let [_, x, _] = axes(project, clip, keyed_edit::local_time(clip, at))?;
    let canvas = 1080. * f64::from(project.canvas.width) / f64::from(project.canvas.height.max(1));
    Some(x[0].hypot(x[1]) / canvas)
}

/// Follows a point of a video. A mask on that video then moves with it, or another clip is pinned to it.
fn track(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let (project, _) = session.project();
    let user = shown_clip(&project, params)?;
    let pin = match params["use"].as_str() { Some("pin") => true, Some("mask") => false, _ => anyhow::bail!("Choose what follows the point.") };
    let clip_id = control::text(params, "clip")?.to_owned();
    anyhow::ensure!(pin != (clip_id == user.id), "Choose another clip to follow.");
    let at = inspector::playhead_time(&project, params);
    let (row, clip) = inspector::find_item(&project, &clip_id).context("The clip to follow is no longer in the project.")?;
    anyhow::ensure!(clip.start <= at && at < clip.end, "Move the playhead over the clip to follow.");
    anyhow::ensure!(bf22_stabilize::settings_of(clip).is_none(), "Turn Stabilize off while you pick the point. You can turn it on again after.");
    anyhow::ensure!(plastic_core::layout::Frame::at(&project, at).slot(&project.tracks[row].id).is_none(),
        "This clip sits in a layout slot here. Pick a moment without the layout.");
    let follow = plastic_core::pin::follow(&project, &clip_id, at)?;
    let number = |key: &str, from: f64, to: f64| params[key].as_f64().filter(|value| (from..=to).contains(value)).context("Tap a point in the picture.");
    let [x, y] = source_point(&project, clip, follow.local, [number("x", 0., 1.)?, number("y", 0., 1.)?]).context("This clip is too small here.")?;
    anyhow::ensure!((0. ..=1.).contains(&x) && (0. ..=1.).contains(&y), "Tap on the picture of \"{}\".", clip.name);
    let seed = PointRef { at: follow.source, x, y, size: number("size", 0.01, 0.5)? };
    let source = bf22_stabilize::source_of(&project, &session.dir, clip).filter(|path| path.is_file()).context("This clip's source file is missing.")?;
    let shared = session.clone();
    jobs::start(remote, "subject", "Following a point", Some(&session), move |handle| {
        let path = plastic_media::tracking::track_point(&shared.dir, &source, seed, false, &handle.cancel, report(handle, 0, 1, "Following"))?;
        let followed = path.at(seed.at);
        handle.edit(&shared, "Follow a point", |project| {
            let (_, user) = inspector::find_item(project, &user.id).context("The clip that should follow is gone.")?;
            let op = if pin {
                let (_, clip) = inspector::find_item(project, &clip_id).context("The clip to follow is gone.")?;
                let offset = pin_offset(project, user, clip, at, followed).context("This clip cannot follow a point.")?;
                Op::Patch { item: user.id.clone(), set: json!({"look": {"fx": {"pin": Pin { clip: clip_id.clone(), point: seed, offset }}}}) }
            } else {
                fx_inspector::effect_map(project, &BTreeSet::new(), &user.id, Root::Look, "mask", |mask| {
                    let mut mask = mask.clone();
                    mask.as_object_mut()?.insert("track".into(), json!(seed));
                    Some(mask)
                })
            };
            prepare_project_edit(project, &op).map(|state| (state.project, state.selected))
        })?;
        let lost = path.frames() - path.tracked_frames().min(path.frames());
        Ok(json!({"message": if lost * 5 > path.frames() { "The point was lost in part of the clip. Pick a spot with more detail if it drifts." } else { "Now following the point." }}))
    })
}

/// Keeps `user` where it is at `at`, so it starts to follow without a jump.
fn pin_offset(project: &Project, user: &Item, clip: &Item, at: Time, point: [f64; 2]) -> Option<[f64; 2]> {
    let shown = plastic_core::motion::animate(panels::look_of(user)?, keyed_edit::local_time(user, at));
    let [x, y] = plastic_core::pin::place(project, clip, keyed_edit::local_time(clip, at), None, point)?;
    Some([f64::from(shown.x) - x, f64::from(shown.y) - y])
}

/// Another frame shape. Background clips fill it, and with `follow` the picture moves with the subject.
fn reframe(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let wanted = control::text(params, "aspect")?;
    let &(aspect, ..) = u6d_aspect::ASPECTS.iter().find(|(label, ..)| *label == wanted).context("Choose a supported shape.")?;
    let (follow, copy) = (params["follow"] == true, params["copy"] == true);
    let (dir, shared) = (session.dir.clone(), remote.clone());
    jobs::start(remote, "subject", &format!("Reshaping to {aspect}"), Some(&session), move |handle| {
        let mut target = dir;
        if copy {
            handle.progress(None, "Copying the project");
            target = u5_projects::duplicate(&u5_projects::library_root()?, &target)?.canonicalize()?;
            shared.emit(None, "library.changed", json!({}));
        }
        handle.progress(None, if follow { "Looking for the subject" } else { "Filling the new frame" });
        let mut command = args(&["reframe", "--aspect", aspect]);
        if follow { command.push("--track-subject".into()); }
        command.push("--".into());
        command.push(target.into());
        handle.plastic(&command).with_context(|| if copy { "The copy is in your library, but it could not be reshaped" } else { "The project was not changed" })?;
        Ok(json!({"message": if copy { format!("The {aspect} copy is in your library.") } else { format!("The video is now {aspect}.") }}))
    })
}

/// The playhead as seconds for a command, or None when it is outside the clip, so the command picks the middle.
fn seconds_inside(project: &Project, item: &Item, params: &Value) -> Option<String> {
    let at = inspector::playhead_time(project, params);
    (item.start <= at && at < item.end).then(|| at.secs().to_string())
}

fn auto_colour(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let (project, _) = session.project();
    let item = shown_clip(&project, params)?;
    anyhow::ensure!(matches!(item.content, Content::Video { .. } | Content::Image { .. }), "Select a video or an image.");
    let (mode, title) = match params["mode"].as_str() {
        Some("wb") => ("wb", "Balancing white"),
        Some("color") => ("color", "Setting exposure and contrast"),
        _ => anyhow::bail!("Unknown colour correction."),
    };
    let at = seconds_inside(&project, &item, params);
    let dir = session.dir.clone();
    jobs::start(remote, "subject", title, Some(&session), move |handle| {
        let mut command = args(&["color", "auto", "--mode", mode]);
        if let Some(at) = &at { command.extend(args(&["--at", at])); }
        command.push("--".into());
        command.push(dir.into());
        command.push(item.id.into());
        handle.plastic(&command)
    })
}

/// Moves the colour sliders toward the look of a picture or video in the media library.
fn match_look(remote: &Arc<Remote>, params: &Value) -> Result<Value> {
    let session = remote.session(control::text(params, "project")?)?;
    let (project, _) = session.project();
    let item = shown_clip(&project, params)?;
    anyhow::ensure!(matches!(item.content, Content::Video { .. } | Content::Image { .. }), "Select a video or an image.");
    let media = control::text(params, "media")?;
    anyhow::ensure!(
        !media.contains('/') && !media.contains('\\') && !media.starts_with('~') && !media.starts_with('-'),
        "Invalid reference media ID."
    );
    let entry = project.media.get(media).context("That picture is no longer in the project.")?;
    anyhow::ensure!(
        matches!(entry.kind, plastic_core::model::MediaKind::Video { .. } | plastic_core::model::MediaKind::Image { .. }),
        "Choose a video or an image from this project."
    );
    anyhow::ensure!(
        project.media_path(&session.dir, media).is_some_and(|path| path.is_file()),
        "That picture is no longer in the project."
    );
    let strength = params["strength"].as_f64().filter(|value| (0. ..=1.).contains(value)).context("Choose a strength from 0 to 100%.")?;
    let (dir, reference) = (session.dir.clone(), format!("--reference={media}"));
    jobs::start(remote, "subject", "Matching the look", Some(&session), move |handle| {
        handle.progress(None, "Comparing the pictures");
        let mut command = args(&["grade", &reference, "--strength", &strength.to_string(), "--"]);
        command.push(dir.into());
        command.push(item.id.into());
        handle.plastic(&command)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fx_inspector::tests::{commit, project};

    fn item(project: &Project, id: &str) -> Item { inspector::find_item(project, id).unwrap().1.clone() }

    #[test]
    fn a_tapped_point_is_the_source_point_that_shows_there() {
        let turned = commit(&project(), &Op::Patch { item: "a".into(), set: json!({"look": {
            "transform": {"x": 120., "y": -40., "scale": 1.5, "rotation": 30., "flip_x": true}, "anchor": {"x": -0.5, "y": 0.5},
        }}) });
        let clip = item(&turned, "a");
        for point in [[0.5, 0.5], [0.2, 0.7], [0.9, 0.1]] {
            let [x, y] = plastic_core::pin::place(&turned, &clip, Time::ZERO, None, point).unwrap();
            let [u, v] = source_point(&turned, &clip, Time::ZERO, [x / 1920. + 0.5, y / 1080. + 0.5]).unwrap();
            assert!((u - point[0]).abs() < 1e-6 && (v - point[1]).abs() < 1e-6, "{point:?} came back as {u}, {v}");
        }
        assert!((width_on_canvas(&turned, &clip, Time::ZERO).unwrap() - 1.5).abs() < 1e-6);
    }

    #[test]
    fn a_pinned_clip_stays_where_it_is_when_it_starts_to_follow() {
        let moved = commit(&project(), &Op::Patch { item: "img".into(), set: json!({"look": {"transform": {"x": 300., "y": 80.}}}) });
        let (user, clip) = (item(&moved, "img"), item(&moved, "a"));
        let offset = pin_offset(&moved, &user, &clip, Time::ZERO, [0.25, 0.5]).unwrap();
        let [x, y] = plastic_core::pin::place(&moved, &clip, Time::ZERO, None, [0.25, 0.5]).unwrap();
        assert!((x + offset[0] - 300.).abs() < 1e-3 && (y + offset[1] - 80.).abs() < 1e-3);
    }

    #[test]
    fn face_blur_waits_for_the_faces() {
        let base = project();
        let dir = std::path::Path::new("/none");
        assert!(!faces_ready(&base, dir, &BTreeSet::from(["a".into()]), "a"));
        assert_eq!(sources(&base, dir, &BTreeSet::from(["a".into(), "b".into(), "img".into()]), "a").len(), 1, "two clips of one file are one job");
    }

    #[test]
    fn match_look_rejects_path_like_or_non_visual_media_ids() {
        let scratch = crate::PreviewCache::new(true).unwrap();
        let dir = scratch.path.join("demo.plastic");
        let mut base = project();
        base.media.insert("~/secret.png".into(), plastic_core::model::Media {
            name: "Secret".into(), path: "secret.png".into(),
            kind: plastic_core::model::MediaKind::Image { width: 16, height: 16 },
        });
        base.media.insert("tone".into(), plastic_core::model::Media {
            name: "Tone".into(), path: "tone.wav".into(),
            kind: plastic_core::model::MediaKind::Audio { duration: Time::from_millis(1000) },
        });
        base.save_new(&dir).unwrap();
        std::fs::write(dir.join("secret.png"), b"x").unwrap();
        std::fs::write(dir.join("tone.wav"), b"x").unwrap();
        let remote = Arc::new(Remote {
            state: scratch.path.clone(), port: 0, sessions: Default::default(), events: broadcast::channel(16).0,
            jobs: Default::default(), phones: Default::default(), chat: Default::default(),
        });
        lock(&remote.sessions).insert("p".into(), Arc::new(session::Session::open("p", &dir).unwrap()));
        assert!(match_look(&remote, &json!({"project": "p", "item": "a", "media": "~/secret.png", "strength": 0.5})).is_err());
        assert!(match_look(&remote, &json!({"project": "p", "item": "a", "media": "tone", "strength": 0.5})).is_err());
    }
}

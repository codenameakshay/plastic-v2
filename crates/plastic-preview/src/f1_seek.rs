use super::*;
use plastic_core::model::Content;

pub(crate) fn app_seek_frame(at: f64, fps: u32) -> u64 {
    (at * f64::from(fps)) as u64
}

pub(crate) fn caption_seek_frame(project: &Project, id: &str) -> Option<u64> {
    let (row, index) = ops::find(project, id)?;
    let item = &project.tracks[row].items[index];
    matches!(item.content, Content::Caption { .. })
        .then(|| item.start.frame_ceil(project.canvas.fps))
}

fn picture_matches_clock(target: u64, shown: u64, running: bool) -> bool {
    running || shown == target
}

impl Preview {
    pub(crate) fn seek_transcript_caption(&mut self, id: &str) -> bool {
        let Some(frame) = caption_seek_frame(&self.project, id) else {
            return false;
        };
        self.selection.clear();
        self.select_item(id.to_owned(), false, false);
        self.pause();
        self.seek(frame);
        true
    }

    pub(crate) fn visible_picture_playhead(&self) -> Option<f64> {
        let running = self.playing.is_some() && self.buffering.is_none();
        displayed_playhead(
            self.image.is_some() && picture_matches_clock(self.target, self.shown, running),
            self.shown,
            self.fps,
            self.error.is_some(),
        )
    }

    pub(crate) fn exact_preview_picture_ready(&self) -> bool {
        self.image.is_some() && self.shown == self.target && self.error.is_none()
            && !self.shown_missing_graphics && !self.asleep()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plastic_core::model::{Item, TrackKind};
    use plastic_core::time::Time;
    use serde_json::{Value, json};
    use std::path::Path;

    fn fixture(dir: &Path) -> Result<()> {
        let time = |seconds: i64| Time::from_millis(seconds * 1000);
        let mut tracks = Vec::new();
        for row in 0..12 {
            let seconds = if row == 11 { 0 } else { 599 };
            let text = if row == 11 {
                "At the beginning"
            } else {
                "Ten minutes later"
            };
            tracks.push(json!({
                "id": format!("track-{row}"), "name": format!("Track {row}"), "kind":"caption",
                "visible": true, "muted": false,
                "items": [{
                    "id": format!("caption-{row}"), "name": text, "type":"caption",
                    "start": time(seconds), "end": time(seconds + 3), "text": text,
                    "words": [], "style": {"preset":"classic","position":"bottom","highlight":"#FFD23F"}
                }]
            }));
        }
        let project: Project = serde_json::from_value(json!({
            "id":"f1", "name":"Timeline sync",
            "canvas":{"width":320,"height":180,"fps":24,"sample_rate":48000},
            "media":{}, "tracks":tracks
        }))?;
        project.save(dir)
    }

    fn mailbox_command(
        app: &mut app::AppFiles,
        dir: &Path,
        id: u64,
        mut msg: Value,
    ) -> Result<app::Command> {
        msg["id"] = json!(id);
        msg["pid"] = json!(std::process::id());
        app::atomic_json(&dir.join(".plastic/command.json"), &msg)?;
        let timeout = Instant::now() + Duration::from_secs(3);
        loop {
            if let Some(command) = app.command()? {
                return Ok(command);
            }
            anyhow::ensure!(
                Instant::now() < timeout,
                "app mailbox did not receive {msg}"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn selected_caption(project: &Project, at: Time) -> Result<(usize, &Item)> {
        project
            .tracks
            .iter()
            .enumerate()
            .filter(|(_, track)| track.kind == TrackKind::Caption)
            .rev()
            .find_map(|(row, track)| {
                track
                    .items
                    .iter()
                    .find(|item| item.start <= at && at < item.end)
                    .map(|item| (row, item))
            })
            .with_context(|| format!("fixture has no caption at {}s", at.secs()))
    }

    #[test]
    fn f1_app_control_seeks_reveal_the_frame_and_caption() -> Result<()> {
        let scratch = PreviewCache::new(true)?;
        let real_copy = std::env::var_os("PLASTIC_F1_MAH4_COPY").map(PathBuf::from);
        let dir = real_copy.as_deref().unwrap_or(&scratch.path);
        if real_copy.is_none() {
            fixture(dir)?;
        }
        std::fs::create_dir_all(dir.join(".plastic"))?;
        let (mut app, project) = app::AppFiles::open(dir)?;
        let fps = project.canvas.fps;
        let total = frame_count(&project);
        let (requests, _, results, _, ahead, _renderer) =
            spawn_renderer(dir.to_path_buf(), project.clone(), PreviewCache::new(true)?);
        let mut view = View {
            zoom: 40.,
            scroll: 0.,
        };
        let width = 1280.;
        let density = timeline::Density::Standard;
        let lanes = 221.;
        let max_scroll = (timeline::tracks_height(&project, density) - lanes).max(0.);
        let mut track_scroll = 0.;
        let mut shown = u64::MAX;
        let mut previous_pixels = Vec::new();
        let original_revision = app.revision.clone();

        for (step, at) in [600., 0.].into_iter().enumerate() {
            let (row, caption) = selected_caption(&project, Time::try_from_secs(at).unwrap())?;
            let select = mailbox_command(
                &mut app,
                dir,
                2 * step as u64 + 1,
                json!({"cmd":"select", "item":caption.id}),
            )?;
            let app::Command::Select(Some(id)) = select else {
                anyhow::bail!("expected clip selection")
            };
            let destination = if step == 0 {
                at
            } else {
                // This is the same caption-to-frame resolution as a transcript row.
                let frame = caption_seek_frame(&project, &id).context("resolve transcript row")?;
                assert_eq!(frame, 0);
                frame as f64 / f64::from(fps)
            };
            let generation = 2 * step as u64 + 2;
            let command = mailbox_command(
                &mut app,
                dir,
                generation,
                json!({"cmd":"seek","at":destination}),
            )?;
            let app::Command::Seek(seconds) = command else {
                anyhow::bail!("expected timeline seek")
            };
            let (target, _) =
                seek_playback(app_seek_frame(seconds, fps), total, None, Instant::now());
            let time = Time::of_frame(target, fps);
            assert_eq!(time.secs(), at);
            assert!(
                !picture_matches_clock(target, shown, false),
                "stale pixels were still visible"
            );

            view.reveal_seek(time, width, Some(caption));
            let (ruler_from, ruler_to) = view.visible_times(width);
            let x = view
                .playhead_x(time, width)
                .context("seek left the playhead outside the ruler")?;
            let (left, clip_w) = timeline::clip_pixels(&view, caption, width)
                .context("selected clip is offscreen")?;
            let (top, height) = timeline::rows(&project, density).nth(row).unwrap();
            track_scroll = timeline::scroll_to_row(track_scroll, (top, height), lanes, max_scroll);
            let (clip_start_x, clip_end_x) = (view.x_of(caption.start), view.x_of(caption.end));
            assert!(ruler_from <= at && at < ruler_to);
            assert!((view.secs_at(x) - at).abs() < 0.000_01);
            assert!((timeline::LABEL_W..width).contains(&clip_start_x) && clip_end_x < width);
            assert!(top + 0.01 >= track_scroll && top + height <= track_scroll + lanes + 0.01);
            if !project.tracks[row].locked {
                for (pointer, mode) in [
                    (left + 1., DragMode::TrimStart),
                    (left + clip_w - 1., DragMode::TrimEnd),
                ] {
                    let (index, hit) = timeline::hit(&project, &view, row, pointer)
                        .context("no trim hit target")?;
                    assert_eq!(hit, mode);
                    assert_eq!(project.tracks[row].items[index].id, id);
                }
            }

            assert!(request_seek(
                &ahead,
                &requests,
                RenderRequest {
                    frame: target,
                    generation
                },
                true,
            ));
            let picture = results
                .recv_timeout(Duration::from_secs(45))?
                .map_err(|err| anyhow::anyhow!(err.message))?;
            shown = picture.frame;
            assert_eq!((shown, picture.generation), (target, generation));
            assert!(!picture.missing_graphics);
            assert!(!picture.bgra.is_empty() && picture.bgra != previous_pixels);
            previous_pixels = picture.bgra;
            assert!(picture_matches_clock(target, shown, false));
            if !app.publish_due() {
                std::thread::sleep(Duration::from_millis(250));
            }
            app.publish(json!({
                "last_command": app.last_command, "frame": target, "selection": id,
                "displayed_playhead": displayed_playhead(true, shown, fps, false),
                "geometry":{"timeline":{"ruler_from":ruler_from, "ruler_to":ruler_to, "playhead_x":x,
                    "scroll":view.scroll, "track_scroll":track_scroll}}
            }))?;
            let reply: Value =
                serde_json::from_slice(&std::fs::read(dir.join(".plastic/app.json"))?)?;
            assert_eq!(reply["last_command"], generation);
            assert_eq!(reply["frame"], target);
            assert_eq!(reply["displayed_playhead"], at);
            assert_eq!(reply["selection"], caption.id);
            if real_copy.is_some() {
                eprintln!("{}", reply);
            }
        }
        assert_eq!(Project::load_revision(dir)?.1, original_revision);
        Ok(())
    }
}

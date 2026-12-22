use super::*;
use plastic_core::model::{Content, Item, Keyframe, MediaKind};
use plastic_core::time::Time;
use plastic_media::cancel::Cancel;
use std::io::Read as _;
use std::path::Path;
use std::process::{Command, Stdio};

type Range = (Time, Time);

pub(crate) struct SilenceJob {
    cancel: Cancel,
    before: Project,
    selected: Vec<String>,
    result: Receiver<Result<Project>>,
}

impl Drop for SilenceJob {
    fn drop(&mut self) { self.cancel.cancel(); }
}

fn analyze(path: &Path, range: Range, cancel: &Cancel) -> Result<Vec<Range>> {
    cancel.check()?;
    let len = range.1 - range.0;
    let mut child = Command::new("ffmpeg")
        .args(["-nostdin", "-hide_banner", "-nostats", "-ss", &range.0.secs().to_string(),
            "-t", &len.secs().to_string(), "-i"])
        .arg(path).args(["-map", "0:a:0", "-af",
            "silencedetect=noise=-38dB:d=0.4", "-f", "null", "-"])
        .stdout(Stdio::null()).stderr(Stdio::piped()).spawn().context("start silence analysis")?;
    let mut stderr = child.stderr.take().expect("piped stderr");
    let read = std::thread::spawn(move || {
        let mut text = String::new();
        stderr.read_to_string(&mut text)?;
        Ok::<_, std::io::Error>(text)
    });
    let status = loop {
        if cancel.is_cancelled() {
            let _ = child.kill();
            break child.wait();
        }
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) => std::thread::sleep(Duration::from_millis(30)),
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                break Err(error);
            }
        }
    };
    let log = read.join().map_err(|_| anyhow::anyhow!("silence analysis output reader stopped"))??;
    cancel.check()?;
    anyhow::ensure!(status?.success(), "silence analysis failed: {}", log.lines().last().unwrap_or_default());
    let mut silences = Vec::new();
    let mut from = None;
    let value_after = |line: &str, key| {
        let value = line.split_once(key)?.1.split_whitespace().next()?.parse().ok()?;
        Some(Time::try_from_secs(value)?.clamp(Time::ZERO, len))
    };
    for line in log.lines() {
        if let Some(start) = value_after(line, "silence_start:") {
            from = Some(start);
        } else if let Some(end) = value_after(line, "silence_end:") && let Some(start) = from.take() {
            silences.push((start, end));
        }
    }
    silences.extend(from.map(|start| (start, len)));
    let pad = Time::from_millis(100);
    Ok(silences.into_iter().filter_map(|(start, end)| {
        let from = if start == Time::ZERO { start } else { start + pad };
        let to = if end == len { end } else { end - pad };
        (to > from).then_some((range.0 + from, range.0 + to))
    }).collect())
}

#[cfg(test)]
#[path = "w2_timeline_wiring_silence.rs"]
mod tests;

fn clip_segments(item: &Item, cuts: &[Range]) -> Result<Vec<Item>> {
    let (_, src_in, _, speed) = item.content.sound().context("clip has no audio")?;
    let to_time = |flicks: f64| Time::try_from_secs(flicks / plastic_core::time::FLICKS_PER_SEC as f64)
        .context("clip timing is out of range");
    let rate = f64::from(speed.constant(&item.id)?);
    anyhow::ensure!(rate > 0. && rate.is_finite(), "clip playback rate is invalid");
    let mut kept = Vec::new();
    let (source_start, source_end) = plastic_core::motion::source_span(speed, src_in,
        item.start, item.end, (item.start, item.end));
    let mut cursor = source_start;
    for &(start, end) in cuts {
        let start = start.clamp(cursor, source_end);
        if start > cursor { kept.push((cursor, start)); }
        cursor = end.clamp(start, source_end);
    }
    if cursor < source_end { kept.push((cursor, source_end)); }
    if speed.reverse { kept.reverse(); }
    let mut at = item.start;
    let count = kept.len();
    kept.into_iter().enumerate().map(|(idx, (start, end))| {
        let mut part = item.clone();
        let first = idx == 0;
        let last = idx + 1 == count;
        let length = to_time((end - start).0 as f64 / rate)?;
        let local = if speed.reverse { speed.source_end.unwrap_or(source_end) - end } else { start - src_in };
        let local = to_time(local.0 as f64 / rate)?;
        part.start = at;
        part.end = at + length;
        at = part.end;
        let (trim, speed, gain) = match &mut part.content {
            Content::Video { src_in, speed, audio, look, .. } => {
                if !first { look.transition_in = None; }
                if !last { look.transition_out = None; }
                for lane in &mut look.keyframes {
                    // Cropping a smooth curve and easing it again changes retained frames.
                    let inside_curve = |at: Time| lane.keyframes.iter().any(|key| key.time < at)
                        && lane.keyframes.iter().any(|key| key.time > at)
                        && !lane.keyframes.iter().any(|key| key.time == at);
                    anyhow::ensure!(!lane.ease_in_out || !(inside_curve(local) || inside_curve(local + length)),
                        "Silence removal would change an eased keyframe curve.");
                    let value = plastic_core::motion::keyframe_value(lane, local);
                    let end_value = plastic_core::motion::keyframe_value(lane, local + length);
                    lane.keyframes.retain(|key| local <= key.time && key.time <= local + length);
                    for key in &mut lane.keyframes { key.time = key.time - local; }
                    if let Some(value) = value
                        && lane.keyframes.first().is_none_or(|key| key.time > Time::ZERO)
                    {
                        lane.keyframes.insert(0, Keyframe { time: Time::ZERO, value, ease: None });
                    }
                    if let Some(value) = end_value
                        && !lane.keyframes.iter().any(|key| key.time == length)
                    {
                        lane.keyframes.push(Keyframe { time: length, value, ease: None });
                    }
                }
                (src_in, speed, audio.as_mut().unwrap())
            }
            Content::Audio { src_in, speed, gain, .. } => (src_in, speed, gain),
            _ => unreachable!(),
        };
        if !first { gain.fade_in = None; }
        if !last { gain.fade_out = None; }
        *trim = start;
        speed.source_end = Some(end);
        Ok(part)
    }).collect()
}

fn replace_silences(project: &mut Project, id: &str, cuts: &[Range]) -> Result<()> {
    if cuts.is_empty() { return Ok(()); }
    let (row, index) = ops::find(project, id).context("selected clip is missing")?;
    let track = &project.tracks[row];
    let item = &track.items[index];
    anyhow::ensure!(!track.locked && track.items.iter().all(|other|
        other.bound_matte().is_none() && !other.unsupported.contains_key(plastic_core::audio_join::CUT_KEY)
            && (other.id == id || other.end <= item.start || other.start >= item.end)),
        "Silence removal needs a lane without overlaps, bound mattes or audio crossfades.");
    let parts = clip_segments(item, cuts)?;
    let saved = item.end - parts.last().map_or(item.start, |part| part.end);
    let end = item.end;
    let track_id = track.id.clone();
    for other in &mut project.tracks[row].items {
        if other.start >= end {
            other.start = other.start - saved;
            other.end = other.end - saved;
        }
    }
    ops::apply(project, &Op::Delete { item: id.into() })?;
    for part in parts {
        ops::apply(project, &Op::Insert { track: track_id.clone(), item: Box::new(part) })?;
    }
    Ok(())
}

impl Preview {
    pub(crate) fn remove_selected_silences(&mut self, ids: Vec<String>) {
        if self.chrome.silence_job.is_some() { return; }
        let mut inputs = Vec::new();
        for id in &ids {
            let Some((row, index)) = ops::find(&self.project, id) else { continue };
            let item = &self.project.tracks[row].items[index];
            let Some((media, src_in, _, speed)) = item.content.sound() else { continue };
            if self.project.tracks[row].locked
                || !self.project.media.get(media).is_some_and(|asset| matches!(asset.kind,
                    MediaKind::Audio { .. } | MediaKind::Video { has_audio: true, .. }))
            { continue; }
            let Some(mut path) = self.project.media_path(&self.dir, media) else { continue };
            if self.no_activate {
                let Ok(root) = self.dir.canonicalize() else { continue };
                let Ok(owned) = path.canonicalize() else { continue };
                if !owned.starts_with(root) || !owned.is_file() { continue; }
                path = owned;
            }
            let range = plastic_core::motion::source_span(speed, src_in, item.start, item.end, (item.start, item.end));
            inputs.push((row, item.start, id.clone(), path, range));
        }
        if inputs.is_empty() {
            self.note = Some("Select an unlocked clip with audio.".into());
            return;
        }
        inputs.sort_by_key(|(row, start, ..)| (*row, *start));
        let before = self.project.clone();
        let mut next = before.clone();
        let selected = self.selection_ids();
        let cancel = Cancel::new();
        let worker_cancel = cancel.clone();
        let (send, result) = channel();
        std::thread::spawn(move || {
            let work = (|| {
                for (_, _, id, path, range) in inputs {
                    let cuts = analyze(&path, range, &worker_cancel)?;
                    replace_silences(&mut next, &id, &cuts)?;
                }
                worker_cancel.check()?;
                let problems = next.problems();
                anyhow::ensure!(problems.is_empty(), "Silence removal: {}", problems.join("; "));
                Ok(next)
            })();
            let _ = send.send(work);
        });
        self.chrome.silence_job = Some(SilenceJob { cancel, before, selected, result });
        self.note = Some("Analyzing silences… (Esc to cancel)".into());
    }

    pub(crate) fn cancel_silence_analysis(&mut self) -> bool {
        if self.chrome.silence_job.take().is_none() { return false; }
        self.note = Some("Silence analysis cancelled.".into());
        true
    }

    pub(crate) fn poll_silence_analysis(&mut self) {
        let Some(job) = &self.chrome.silence_job else { return };
        let ready = match job.result.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err(anyhow::anyhow!("Silence analysis stopped.")),
        };
        let job = self.chrome.silence_job.take().unwrap();
        if self.project != job.before || self.selection_ids() != job.selected {
            self.note = Some("The edit or selection changed. Run Remove silences again.".into());
            return;
        }
        match ready {
            Ok(next) if next == self.project => self.note = Some("No silences found.".into()),
            Ok(next) => {
                self.commit_snapshot(next);
                self.note = Some("Silences removed · Undo to restore".into());
            }
            Err(error) => self.note = Some(format!("{error:#}")),
        }
    }

    pub(crate) fn silence_control(&self, id: &str, cx: &Context<Self>) -> Option<gpui::Stateful<gpui::Div>> {
        let ids = self.clip_audio_ids(Some(id));
        ids.iter().any(|id| ops::find(&self.project, id).is_some_and(|(row, index)|
            !self.project.tracks[row].locked && self.project.tracks[row].items[index].content.sound().is_some()))
            .then(|| self.chrome.measured.editor_action(
                crate::chrome::menu_row("clip-remove-silences", crate::icons::Icon::Split, "Remove silences", "", false),
                "timeline_remove_silences", cx, move |this, _, cx| {
                    this.chrome.clip_menu = None;
                    this.remove_selected_silences(ids.clone());
                    cx.notify();
                }))
    }
}

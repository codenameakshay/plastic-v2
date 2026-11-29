use super::{Cut, Edit, frame};
use plastic_core::model::Project;
use plastic_core::time::FLICKS_PER_SEC;
use std::fmt::Write;

fn timecode(frames: i64, fps: u32) -> String {
    let (frame, fps) = (frames.max(0), i64::from(fps));
    let seconds = frame / fps;
    format!("{:02}:{:02}:{:02}:{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60, frame % fps)
}

/// CMX3600 with the `AX` reel and `FROM CLIP NAME` comments: video lane 1 and audio lanes 1-2,
/// plus an `M2` line for each retimed cut. Returns what the format could not carry.
pub(super) fn write(edit: &Edit, project: &Project) -> (String, Vec<String>) {
    let mut warnings = Vec::new();
    let mut events: Vec<(&str, &Cut)> = edit.picture.first().into_iter().flatten().map(|cut| ("V", cut)).collect();
    for (lane, track) in edit.sound.iter().zip(["A", "A2"]) {
        events.extend(lane.iter().map(|cut| (track, cut)));
    }
    if edit.picture.len() > 1 {
        warnings.push(format!("EDL carries one video track; {} upper video lane(s) were not exported", edit.picture.len() - 1));
    }
    if edit.sound.len() > 2 {
        warnings.push(format!("EDL carries two audio tracks; {} more audio lane(s) were not exported", edit.sound.len() - 2));
    }
    if events.iter().any(|(_, cut)| cut.gain.is_some_and(|gain| gain != 1.0)) {
        warnings.push("EDL cannot carry audio levels; clip volume was not exported".into());
    }
    if !project.markers.is_empty() {
        warnings.push("EDL cannot carry timeline markers".into());
    }
    events.sort_by_key(|(track, cut)| (cut.start, *track != "V", *track));
    let tc = |frames| timecode(frames, edit.fps);
    let mut out = String::from("TITLE: Plastic timeline\nFCM: NON-DROP FRAME\n\n");
    for (n, (track, cut)) in events.into_iter().enumerate() {
        let asset = &edit.assets[&cut.media];
        let rate = f64::from(cut.playback_rate());
        let source_time = asset.clock.timecode_start + cut.source_in;
        let source_frame_duration = asset.clock.frame_duration.0 as f64;
        let source_nominal_fps = (FLICKS_PER_SEC as f64 / source_frame_duration).round() as u32;
        let source_in = if source_nominal_fps == edit.fps {
            (source_time.0 as f64 / source_frame_duration).round() as i64
        } else {
            frame(source_time, edit.fps)
        };
        let source_out = source_in + ((cut.end - cut.start) as f64 * rate).round() as i64;
        let _ = writeln!(out, "{:03}  {:<8} {:<5} C        {} {} {} {}", n + 1, "AX", track, tc(source_in), tc(source_out), tc(cut.start), tc(cut.end));
        if rate != 1.0 || cut.speed.reverse {
            let speed = rate * f64::from(edit.fps) * if cut.speed.reverse { -1.0 } else { 1.0 };
            let _ = writeln!(out, "M2   {:<8} {speed:05.1}                {}", "AX", tc(source_in));
        }
        let name = asset.path.file_name().map_or_else(|| asset.name.clone(), |name| name.to_string_lossy().into_owned());
        let _ = writeln!(out, "* FROM CLIP NAME: {name}\n* SOURCE FILE: {}\n", asset.path.display());
    }
    (out, warnings)
}

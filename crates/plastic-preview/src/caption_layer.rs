use super::*;
use plastic_core::model::{Content, Item};
use plastic_core::plan::{Source, plan_code_frame};
use plastic_core::time::Time;
use plastic_render::caption::SubjectDetection;
use serde_json::json;
use std::collections::{BTreeSet, VecDeque};

const AUTO: &str = "plasticCaptionMask";

#[cfg(test)]
#[path = "gui3_subject_reports.rs"]
mod gui3_subject_reports;

pub(crate) fn underlays<'a>(
    project: &'a Project,
    caption_track: usize,
    caption: &Item,
) -> impl Iterator<Item = (&'a Item, bool)> {
    project
        .tracks
        .iter()
        .enumerate()
        .filter(|(_, track)| track.visible)
        .flat_map(|(index, track)| track.items.iter().map(move |item| (index, item, track.locked)))
        .filter_map(move |(index, item, locked)| {
            (matches!(&item.content, Content::Video { .. })
                && item.bound_matte().is_none()
                && !item.hidden
                && item.start < caption.end
                && caption.start < item.end
                && (item.z_index < caption.z_index
                    || (item.z_index == caption.z_index && index > caption_track)))
                .then_some((item, locked))
        })
}

fn occlusion(item: &Item) -> Option<&serde_json::Value> {
    let Content::Video { look, .. } = &item.content else {
        return None;
    };
    look.source_mattes.as_ref()?.subject_occlusion.as_ref()
}

pub fn composition_edits(project: &Project, captions: &[String], behind: bool) -> Vec<Op> {
    let mut ops = Vec::new();
    let mut keep = BTreeSet::new();
    let mut enable = BTreeSet::new();
    for (index, track) in project.tracks.iter().enumerate() {
        for item in &track.items {
            let selected = !track.locked
                && matches!(item.content, Content::Caption { .. })
                && captions.contains(&item.id);
            if selected && item.behind_subject() != behind {
                ops.push(Op::Patch { item: item.id.clone(), set: json!({
                    "unsupported": {
                        "captionComposition": {"mode": if behind { "behind-subject" } else { "front" }, "fallback":"front"}
                    }
                }) });
            }
            if if selected {
                behind
            } else {
                item.behind_subject()
            } {
                for (video, locked) in underlays(project, index, item) {
                    keep.insert(video.id.as_str());
                    if selected && !locked && occlusion(video).is_none() {
                        enable.insert(video.id.as_str());
                    }
                }
            }
        }
    }
    for id in enable {
        ops.push(Op::Patch { item: id.into(), set: json!({
            "look": {"source_mattes": {"subject_occlusion": {"enabled":true, "status":"ready", (AUTO):true}}}
        }) });
    }
    if !behind {
        for item in project
            .tracks
            .iter()
            .filter(|track| !track.locked)
            .flat_map(|track| &track.items)
        {
            if !keep.contains(item.id.as_str())
                && occlusion(item).is_some_and(|attr| attr[AUTO] == true)
            {
                ops.push(Op::Patch {
                    item: item.id.clone(),
                    set: json!({
                        "look": {"source_mattes": {"subject_occlusion": null}}
                    }),
                });
            }
        }
    }
    ops
}

fn frame_matte_sources<'a>(project: &'a Project, caption: &Item, frame: u64) -> Vec<(&'a str, Time)> {
    if !caption.behind_subject() {
        return Vec::new();
    }
    let layers = plan_code_frame(project, frame);
    let Some(index) = layers.iter().position(|layer| layer.item.id == caption.id) else {
        return Vec::new();
    };
    layers[..index]
        .iter()
        .filter_map(|layer| {
            let Source::Video { at, .. } = layer.source else {
                return None;
            };
            let (from, to) = plastic_core::matte::authored_range(occlusion(layer.item)?)
                .ok()??;
            (from <= at && at <= to).then_some((layer.item.id.as_str(), at))
        })
        .collect()
}

type SubjectWindow = (String, (Time, Time), SubjectDetection);
pub(crate) type DetectionUpdate = (u64, SubjectWindow);

#[derive(Default)]
pub(crate) struct SubjectReports(VecDeque<SubjectWindow>);

impl SubjectReports {
    pub fn record(&mut self, window: SubjectWindow) -> bool {
        let (item, span, state) = &window;
        if let Some(index) = self.0.iter().position(|(id, range, _)| id == item && range == span) {
            if self.0[index].2 == *state {
                return false;
            }
            self.0.remove(index);
        }
        if self.0.len() == 128 {
            self.0.pop_front();
        }
        self.0.push_back(window);
        true
    }

    fn status(&self, item: &str, at: Time) -> Option<SubjectDetection> {
        self.0.iter().rev().find(|(id, (from, to), _)| id == item && *from <= at && at <= *to)
            .map(|(_, _, state)| *state)
    }

    fn caption_status(&self, sources: &[(&str, Time)]) -> Option<(&'static str, &'static str)> {
        let states: Vec<_> = sources.iter().map(|(id, at)| self.status(id, *at)).collect();
        if states.contains(&Some(SubjectDetection::Detecting)) {
            Some(("Detecting person…", "caption_subject_detecting"))
        } else if !states.is_empty() && states.iter().all(|state| {
            matches!(state, Some(SubjectDetection::Detected { subject_frames: Some(0), .. }))
        }) {
            Some(("No person found", "caption_subject_no_person"))
        } else if states.iter().all(|state| matches!(state,
            Some(SubjectDetection::SavedMask | SubjectDetection::Detected { subject_frames: Some(_), .. })
        )) && states.iter().any(|state| {
            matches!(state, Some(SubjectDetection::SavedMask)
                | Some(SubjectDetection::Detected { subject_frames: Some(1..), .. }))
        }) {
            Some(("Subject matte ready", "caption_subject_ready"))
        } else {
            None
        }
    }
}

fn failed_source(message: &str) -> Option<&str> {
    let (id, _) = message.strip_prefix("prepare subject occlusion for ")?.split_once(": ")?;
    Some(id)
}

/// What the renderer said about the person behind this caption at `frame`.
pub(crate) fn detection_label(
    reports: &SubjectReports, project: &Project, item: &Item, frame: u64,
) -> Option<(&'static str, &'static str)> {
    reports.caption_status(&frame_matte_sources(project, item, frame))
}

/// Whether a preview error at `frame` is about the person mask that this caption needs.
pub(crate) fn matte_failed(project: &Project, item: &Item, frame: u64, message: &str) -> bool {
    failed_source(message).is_some_and(|source| {
        frame_matte_sources(project, item, frame).iter().any(|(id, _)| *id == source)
    })
}

impl Preview {
    pub fn caption_detection(&self, item: &Item) -> Option<(&'static str, &'static str)> {
        detection_label(&self.subject_reports, &self.project, item, self.target)
    }

    /// Report readiness for the actual picture requested, not other clips.
    pub fn caption_matte_pending(&self, item: &Item) -> bool {
        !self.renderer_disconnected
            && self.shown != self.target
            && self.error.is_none()
            && !frame_matte_sources(&self.project, item, self.target).is_empty()
    }

    pub fn caption_matte_failed(&self, item: &Item) -> bool {
        !self.renderer_disconnected
            && self.error.as_ref().is_some_and(|(frame, message)| {
                *frame == Some(self.target) && matte_failed(&self.project, item, self.target, message)
            })
    }

    pub fn retry_caption_matte(&mut self) {
        if self.selected_item().is_some_and(|item| self.caption_matte_failed(item)) {
            self.error = None;
            // The renderer drops failed subject mask windows. Resubmit the
            // project to clear composed frames, then request the target again.
            self.send_project(Arc::new(self.project.clone()));
        }
    }

    pub fn toggle_caption_layer(&mut self) {
        let Some(item) = self.selected_item() else {
            return;
        };
        let Some((index, _)) = ops::find(&self.project, &item.id) else {
            return;
        };
        let behind = !item.behind_subject();
        if behind && underlays(&self.project, index, item).next().is_none() {
            self.note = Some("No video under this caption".into());
            return;
        }
        let ops = composition_edits(&self.project, std::slice::from_ref(&item.id), behind);
        self.edit_with_selection(Op::Batch { ops }, true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifies_only_the_selected_captions_active_source_clock_matte() {
        let project: Project = serde_json::from_value(json!({
            "id": "subject-proof", "name": "Subject proof",
            "canvas": {"width": 320, "height": 180, "fps": 30, "sample_rate": 48000},
            "media": {},
            "tracks": [
                {"id":"top", "name":"Top", "kind":"video", "visible":true, "muted":false,
                 "items":[video("above")]},
                {"id":"captions", "name":"Captions", "kind":"caption", "visible":true, "muted":false,
                 "items":[{"id":"caption", "name":"Caption", "type":"caption", "start":0,
                           "end":1411200000, "text":"Subject", "words":[],
                           "style":{"preset":"classic","highlight":"#FFFFFF"},
                           "unsupported":{"captionComposition":{"mode":"behind-subject","fallback":"front"}}}]},
                {"id":"video", "name":"Video", "kind":"video", "visible":true, "muted":false,
                 "items":[video("below")]}
            ]
        })).unwrap();
        let caption = &project.tracks[1].items[0];
        assert!(frame_matte_sources(&project, caption, 0).is_empty());
        assert_eq!(frame_matte_sources(&project, caption, 30), [("below", Time::from_millis(2000))]);
        assert!(frame_matte_sources(&project, caption, 60).is_empty());
        assert_eq!(failed_source("prepare subject occlusion for below: decoder failed"), Some("below"));
        assert_eq!(failed_source("draw caption: text prepare subject occlusion for below: decoder failed"), None);
    }

    fn video(id: &str) -> serde_json::Value {
        let mut look = serde_json::to_value(plastic_core::model::Look::default()).unwrap();
        look["source_mattes"] = json!({"subject_occlusion":{
            "enabled":true, "status":"ready", "sourceRange":{"startTime":1.5, "endTime":2.5}
        }});
        json!({
            "id":id, "name":id, "type":"video", "start":0, "end":1411200000, "media":"speaker",
            "src_in":705600000, "look":look
        })
    }
}

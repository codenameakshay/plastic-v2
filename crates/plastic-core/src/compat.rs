use crate::model::{Content, Project, FORMAT, VERSION};
use anyhow::{Context, Result};
use serde::Deserialize;
use std::collections::BTreeSet;

const VIDEO_STABILIZE: &str = "video-stabilize-v1";
const TRACK_UNSUPPORTED_TSX: &str = "track-unsupported-tsx-v1";
const PRO_EFFECTS: &str = "pro-effects-v1";
const SUPPORTED_FEATURES: &[&str] = &[VIDEO_STABILIZE, TRACK_UNSUPPORTED_TSX, PRO_EFFECTS];

#[derive(Debug)]
pub struct IncompatibleProject(String);

impl std::fmt::Display for IncompatibleProject {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Restart to update: this project requires {}.", self.0)
    }
}

impl std::error::Error for IncompatibleProject {}

pub(crate) fn required_features(project: &Project) -> Vec<String> {
    let mut features = BTreeSet::new();
    if project.tracks.iter().flat_map(|track| &track.items).any(|item| {
        matches!(&item.content, Content::Video { look, .. } if look.stabilize.is_some())
    }) {
        features.insert(VIDEO_STABILIZE.to_string());
    }
    const TSX_TRACK_ATTRIBUTES: &[&str] = &["id", "kind", "name", "visible", "muted", "locked", "solo"];
    if project.tracks.iter().any(|track| track.unsupported.keys()
        .any(|key| TSX_TRACK_ATTRIBUTES.contains(&key.as_str())))
    {
        features.insert(TRACK_UNSUPPORTED_TSX.to_string());
    }
    if crate::fx::uses_pro_effects(project) {
        features.insert(PRO_EFFECTS.to_string());
    }
    features.into_iter().collect()
}

pub(crate) fn check_envelope(bytes: &[u8]) -> Result<()> {
    #[derive(Deserialize)]
    struct Header {
        format: String,
        version: u32,
        #[serde(default)]
        required_features: Vec<String>,
    }
    let header: Header = serde_json::from_slice(bytes).context("parse project compatibility header")?;
    if header.format != FORMAT {
        return Err(IncompatibleProject(format!("project format {:?}", header.format)).into());
    }
    if header.version != VERSION {
        return Err(IncompatibleProject(format!("project format v{}", header.version)).into());
    }
    let unknown: BTreeSet<_> = header.required_features.iter().map(String::as_str)
        .filter(|feature| !SUPPORTED_FEATURES.contains(feature)).collect();
    if !unknown.is_empty() {
        return Err(IncompatibleProject(format!("unknown features ({})", join(unknown))).into());
    }
    Ok(())
}

/// Only unknown schema members indicate a future-format project that should
/// require an update. Malformed known values remain ordinary parse errors so
/// recovery can offer repair instead of permanently locking the file.
pub(crate) fn classify_decode_error(error: serde_json::Error) -> anyhow::Error {
    let message = error.to_string();
    if message.starts_with("unknown field `plastic`") {
        return IncompatibleProject("residual TSX plastic patch".into()).into();
    }
    if message.starts_with("unknown field ") || message.starts_with("unknown variant ") {
        IncompatibleProject(message).into()
    } else {
        error.into()
    }
}

pub fn check_project(project: &Project) -> Result<()> {
    let unknown: BTreeSet<_> = project.tracks.iter().flat_map(|track| &track.items)
        .filter_map(|item| match &item.content {
            Content::Video { look, .. } | Content::Image { look, .. }
            | Content::Code { look, .. } | Content::Text { look, .. } => Some(look),
            _ => None,
        })
        .flat_map(|look| look.extensions.keys().map(String::as_str)).collect();
    if !unknown.is_empty() {
        return Err(IncompatibleProject(format!("unknown clip attributes ({})", join(unknown))).into());
    }
    Ok(())
}

fn join(values: BTreeSet<&str>) -> String {
    values.into_iter().map(|value| format!("{value:?}")).collect::<Vec<_>>().join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Look, ProjectFile};
    use serde_json::json;

    #[test]
    fn stabilization_marks_the_file_without_breaking_unmarked_revisions() -> Result<()> {
        let mut project: Project = serde_json::from_value(json!({
            "id": "test", "name": "Test",
            "canvas": {"width": 320, "height": 180, "fps": 30, "sample_rate": 48000},
            "media": {"v": {"name": "clip", "path": "clip.mov", "type": "video", "width": 320,
                "height": 180, "duration": "2s", "has_audio": false}},
            "tracks": [{"id": "video", "name": "Video", "kind": "video", "visible": true, "muted": false,
                "items": [{"id": "v", "name": "clip", "start": 0, "end": "1s", "type": "video",
                    "media": "v", "src_in": 0, "audio": null,
                    "look": Look { stabilize: Some(Default::default()), ..Look::default() }}]}]
        }))?;
        assert_eq!(required_features(&project), [VIDEO_STABILIZE]);
        project.tracks[0].unsupported.insert("kind".into(), json!("future-track-kind"));
        let envelope = ProjectFile::new(project.clone());
        assert_eq!(envelope.required_features, [TRACK_UNSUPPORTED_TSX, VIDEO_STABILIZE]);
        assert_eq!(Project::from_bytes(&serde_json::to_vec(&envelope)?)?, project);
        let mut legacy = serde_json::to_value(envelope)?;
        legacy.as_object_mut().unwrap().remove("required_features");
        assert_eq!(Project::from_bytes(&serde_json::to_vec(&legacy)?)?, project);
        Ok(())
    }

    #[test]
    fn future_requirements_are_reported_before_decoding_future_content() {
        let error = Project::from_bytes(br#"{
            "format":"plastic-project","version":1,
            "required_features":["track-unsupported-tsx-v1","video-stabilize-v1","future-clip-v2"],
            "project":{"tracks":[{"items":[{"type":"a_new_clip_type"}]}]}
        }"#).unwrap_err();
        assert!(error.is::<IncompatibleProject>(), "{error:#}");
        assert!(error.to_string().contains("future-clip-v2"));
    }

    #[test]
    fn unknown_envelope_project_and_canvas_fields_fail_closed() {
        for (label, field) in [("project envelope", "futureEnvelope"), ("project", "futureProject"), ("canvas", "future_view")] {
            let mut raw = serde_json::json!({
                "format":"plastic-project", "version":1,
                "project":{
                    "id":"test", "name":"Test",
                    "canvas":{"width":320,"height":180,"fps":30,"sample_rate":48000},
                    "media":{}, "tracks":[]
                }
            });
            let parent = match label { "project envelope" => &mut raw, "project" => &mut raw["project"], _ => &mut raw["project"]["canvas"] };
            parent[field] = serde_json::json!({"mode":"stereo"});
            let error = Project::from_bytes(&serde_json::to_vec(&raw).unwrap()).unwrap_err();
            assert!(error.is::<IncompatibleProject>(), "{error:#}");
            assert!(error.to_string().contains(field), "{error:#}");
        }
    }

    #[test]
    fn nested_transform_unknown_and_tsx_patch_fail_bare_parse_but_defaults_are_allowed() {
        let base = json!({
            "id":"test", "name":"Test",
            "canvas":{"width":320,"height":180,"fps":30,"sample_rate":48000},
            "media":{},
            "tracks":[{"id":"t","name":"T","kind":"video","visible":true,"muted":false,
                "items":[{"id":"i","name":"I","start":0,"end":1000000,"type":"text","text":"ok","style":{},
                    "look":{"transform":{"x":0,"y":0,"scale":1,"rotation":0,"flip_x":false}}}]}]
        });
        assert!(Project::parse_bare(&serde_json::to_vec(&base).unwrap()).is_ok());

        let mut shear = base.clone();
        shear["tracks"][0]["items"][0]["look"]["transform"]["shear_x"] = json!(2);
        let error = Project::parse_bare(&serde_json::to_vec(&shear).unwrap()).unwrap_err();
        assert!(error.is::<IncompatibleProject>(), "{error:#}");
        assert!(error.to_string().contains("shear_x"), "{error:#}");

        let mut future_speed = base.clone();
        future_speed["tracks"][0]["kind"] = json!("audio");
        future_speed["tracks"][0]["items"][0] = json!({"id":"i","name":"I","start":0,"end":1000000,
            "type":"audio","media":"m","src_in":0,"gain":{"volume":100},"speed":{"rate":1,"future":true}});
        let error = Project::parse_bare(&serde_json::to_vec(&future_speed).unwrap()).unwrap_err();
        assert!(error.is::<IncompatibleProject>(), "{error:#}");
        assert!(error.to_string().contains("future"), "{error:#}");

        let mut future_stabilize = base.clone();
        future_stabilize["tracks"][0]["items"][0]["look"]["stabilize"] = json!({
            "mode":"smooth", "strength":0.75, "zoom":"auto", "future":true
        });
        let error = Project::parse_bare(&serde_json::to_vec(&future_stabilize).unwrap()).unwrap_err();
        assert!(error.is::<IncompatibleProject>(), "{error:#}");
        assert!(error.to_string().contains("future"), "{error:#}");

        let mut future_zoom = base.clone();
        future_zoom["tracks"][0]["kind"] = json!("layout");
        future_zoom["tracks"][0]["items"][0] = json!({
            "id":"i", "name":"I", "start":0, "end":1000000, "type":"layout_zoom",
            "zoom":{"scale":1.5,"center_x":0,"center_y":0,"ease_duration":0.75,"future":true}
        });
        let error = Project::parse_bare(&serde_json::to_vec(&future_zoom).unwrap()).unwrap_err();
        assert!(error.is::<IncompatibleProject>(), "{error:#}");
        assert!(error.to_string().contains("future"), "{error:#}");

        let mut future_asset = base.clone();
        future_asset["media"]["graphic"] = json!({
            "name":"Graphic", "path":"graphic.tsx", "type":"code", "source":"export default () => null;",
            "width":320, "height":180, "assets":{"badge":{"media":"image","in":0.5,"loop":true,"future":true}}
        });
        let error = Project::parse_bare(&serde_json::to_vec(&future_asset).unwrap()).unwrap_err();
        assert!(error.is::<IncompatibleProject>(), "{error:#}");
        assert!(error.to_string().contains("future"), "{error:#}");

        let mut future_track = base.clone();
        future_track["tracks"][0]["futureTrack"] = json!(1);
        let error = Project::parse_bare(&serde_json::to_vec(&future_track).unwrap()).unwrap_err();
        assert!(error.is::<IncompatibleProject>(), "{error:#}");
        assert!(error.to_string().contains("futureTrack"), "{error:#}");

        let mut patch = base;
        patch["tracks"][0]["items"][0]["plastic"] = json!({"look":{"future":true}});
        let error = Project::parse_bare(&serde_json::to_vec(&patch).unwrap()).unwrap_err();
        assert!(error.is::<IncompatibleProject>(), "{error:#}");
        assert!(error.to_string().contains("residual TSX plastic patch"), "{error:#}");
    }

    #[test]
    fn envelope_requires_supported_marker_and_version() {
        for (format, version) in [("future-project", 1), ("plastic-project", VERSION + 1)] {
            let raw = json!({"format":format,"version":version,"project":{}});
            let error = Project::parse_enveloped(&serde_json::to_vec(&raw).unwrap()).unwrap_err();
            assert!(error.is::<IncompatibleProject>(), "{error:#}");
        }
    }

    #[test]
    fn malformed_known_field_stays_a_repairable_parse_error() {
        let project = json!({
            "id":"test", "name":"Test",
            "canvas":{"width":"unknown field","height":180,"fps":30,"sample_rate":48000},
            "media":{}, "tracks":[]
        });
        let error = Project::parse_bare(&serde_json::to_vec(&project).unwrap()).unwrap_err();
        assert!(!error.is::<IncompatibleProject>(), "{error:#}");
        assert!(format!("{error:#}").contains("invalid type"), "{error:#}");
    }

    #[test]
    fn native_look_extensions_block_editor_compat_but_legacy_source_metadata_does_not() -> Result<()> {
        let mut project: Project = serde_json::from_value(json!({
            "id":"test", "name":"Test",
            "canvas":{"width":320,"height":180,"fps":30,"sample_rate":48000},
            "media":{"v":{"name":"clip","path":"clip.mov","type":"video","width":320,
                "height":180,"duration":"2s","has_audio":false}},
            "tracks":[{"id":"video","name":"Video","kind":"video","visible":true,"muted":false,
                "items":[{"id":"v","name":"clip","start":0,"end":"1s","type":"video","media":"v",
                    "src_in":0,"audio":null,"look":{"transform":{"x":0,"y":0,"scale":1,"rotation":0}},
                    "unsupported":{"futureSourceAttribute":{"legacy":true}}}]}]
        }))?;
        check_project(&project)?;

        let Content::Video { look, .. } = &mut project.tracks[0].items[0].content else { panic!("expected video") };
        look.extensions.insert("futureNativeLook".into(), json!({"mode":"cinematic"}));
        look.extensions.insert("futureNativeCurve".into(), json!({"points":[[0,0],[1,1]]}));
        let error = check_project(&project).unwrap_err();
        assert!(error.is::<IncompatibleProject>(), "{error:#}");
        assert!(error.to_string().contains("futureNativeLook"));
        assert!(error.to_string().contains("futureNativeCurve"));
        Ok(())
    }
}

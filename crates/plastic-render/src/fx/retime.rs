//! Frame blend, optical-flow slow motion and morph cuts. The work is on the CPU, on a clip's
//! decoded NV12 frame before upload; the shader hook is not called. Owns `FX.v[43..44]`.
use super::{Layer, Prepared};
use anyhow::{Context, Result, bail};
use plastic_core::fx::Interpolation;
use plastic_core::model::{Content, Item, Project, TrackKind};
use plastic_core::motion;
use plastic_core::time::Time;
use plastic_media::cancel::Cancel;
use plastic_media::retime::{Pick, Request};
use plastic_media::video::{Nv12, VideoSource, bracket};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

pub const SLOTS: std::ops::Range<usize> = 43..44;

pub const WGSL: &str = "
fn fx_retime(c: vec4<f32>, uv: vec2<f32>) -> vec4<f32> {
    return c;
}
";

pub fn pack(_layer: &Layer<'_>, _out: &mut Prepared) {}

pub const MORPH_CUT: &str = "morph-cut";

/// One clip at one output frame.
pub struct Clip<'a> {
    pub project: &'a Project,
    pub dir: &'a Path,
    pub item: &'a Item,
    /// Timeline time minus the item start.
    pub local: Time,
    /// The source time the plan decoded.
    pub at: Time,
    /// Export refuses to stand in blend for flow frames that are not built.
    pub exporting: bool,
}

/// A frame that replaces the decoded one. `version` changes whenever the pixels do.
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub version: i64,
    pub data: Nv12,
    /// The frame is BT.2020 HLG YCbCr (P010 when `p010`), like its source.
    pub hlg: bool,
    pub p010: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Kind {
    Flow,
    Morph,
}

struct Plan {
    request: Request,
    target: PathBuf,
}

/// Plans and open intermediates of one renderer. Drop it when the project changes.
#[derive(Default)]
pub struct Retime {
    plans: HashMap<(String, Kind), Option<Plan>>,
    sources: HashMap<PathBuf, VideoSource>,
}

impl Retime {
    /// The clip's frame with retiming applied; None keeps the decoded frame. `video` is the
    /// clip's open source, used for frame blend.
    pub fn fetch(&mut self, clip: &Clip<'_>, video: Option<&mut VideoSource>) -> Result<Option<Frame>> {
        let Content::Video { speed, .. } = &clip.item.content else { return Ok(None) };
        if morph_window(clip.item).is_some_and(|d| clip.local >= Time::ZERO && clip.local < d) {
            match self.intermediate(clip, Kind::Morph)? {
                Some(frame) => return Ok(Some(frame)),
                None if clip.exporting => bail!("morph cut frames for clip {} are not built", clip.item.id),
                None => {}
            }
        }
        match speed.interpolation {
            Interpolation::Nearest => return Ok(None),
            Interpolation::Flow if clip.local >= Time::ZERO => match self.intermediate(clip, Kind::Flow)? {
                Some(frame) => return Ok(Some(frame)),
                None if clip.exporting => bail!("optical-flow frames for clip {} are not built", clip.item.id),
                None => {}
            },
            _ => {}
        }
        let Some(video) = video else { return Ok(None) };
        let pair = video.frame_pair(clip.at)?;
        Ok(Some(Frame { width: video.width, height: video.height, version: clip.at.0, data: pair.blend(), hlg: video.hlg, p010: video.p010 }))
    }

    fn intermediate(&mut self, clip: &Clip<'_>, kind: Kind) -> Result<Option<Frame>> {
        let key = (clip.item.id.clone(), kind);
        if !self.plans.contains_key(&key) {
            let plan = request(clip.project, clip.dir, clip.item, kind)
                .and_then(|request| request.map(|request| Ok(Plan { target: request.target(clip.dir)?, request })).transpose());
            // The viewer plays an invalid morph cut as a plain cut; export and verify report it.
            let plan = match plan {
                Err(error) if clip.exporting => return Err(error),
                plan => plan.ok().flatten(),
            };
            self.plans.insert(key.clone(), plan);
        }
        let Some(plan) = &self.plans[&key] else { return Ok(None) };
        if !self.sources.contains_key(&plan.target) {
            if plan.request.cached(clip.dir).as_ref() != Some(&plan.target) {
                return Ok(None);
            }
            let source = if clip.exporting { VideoSource::open_for_export(&plan.target) } else { VideoSource::open(&plan.target) }
                .with_context(|| format!("open flow frames {}", plan.target.display()))?;
            self.sources.insert(plan.target.clone(), source);
        }
        let source = self.sources.get_mut(&plan.target).context("flow source opened")?;
        let first = Time::of_frame(clip.item.start.frame_ceil(clip.project.canvas.fps), clip.project.canvas.fps);
        let (index, data) = source.frame_at_with_index((clip.item.start + clip.local - first).max(Time::ZERO))?;
        let mut version = std::collections::hash_map::DefaultHasher::new();
        (&plan.target, index).hash(&mut version);
        // ponytail: flow and morph intermediates stay 8-bit, so retimed HLG clips carry 8-bit BT.2020 HLG (`source.hlg` is true, `source.p010` is false).
        Ok(Some(Frame { width: source.width, height: source.height, version: version.finish() as i64, data, hlg: source.hlg, p010: source.p010 }))
    }
}

/// The morph window of a clip whose incoming transition is a morph cut.
fn morph_window(item: &Item) -> Option<Time> {
    let Content::Video { look, .. } = &item.content else { return None };
    let tr = look.transition_in.as_ref().filter(|tr| tr.preset == MORPH_CUT)?;
    let d = tr.duration.or_else(|| Time::try_from_secs(f64::from(motion::default_duration(MORPH_CUT))))?;
    Some(d.min(item.end - item.start)).filter(|d| *d > Time::ZERO)
}

/// The clip a morph cut starts from, or why it cannot have one.
fn morph_from<'a>(project: &'a Project, item: &Item) -> Result<&'a Item> {
    let Content::Video { media, .. } = &item.content else { bail!("clip {}: morph-cut only applies to video", item.id) };
    let (ti, _) = plastic_core::ops::find(project, &item.id).with_context(|| format!("unknown clip {}", item.id))?;
    let prev = project.tracks[ti].items.iter()
        .filter(|o| o.id != item.id && !o.hidden && (o.end - item.start).0.abs() <= Time::from_millis(1).0)
        .max_by_key(|o| (o.start, o.end))
        .with_context(|| format!("clip {}: morph-cut needs a clip on its track that ends where it starts", item.id))?;
    match &prev.content {
        Content::Video { media: from, look, .. } if from == media => {
            if look.transition_out.is_some() {
                bail!("clip {}: morph-cut cannot follow the transitionOut of clip {}; remove one of them", item.id, prev.id);
            }
            Ok(prev)
        }
        _ => bail!("clip {}: morph-cut needs both clips from the same source; clip {} is not from {media}", item.id, prev.id),
    }
}

/// Why a clip's morph cut cannot render, for `verify`.
pub fn morph_problem(project: &Project, item: &Item) -> Option<String> {
    morph_window(item)?;
    morph_from(project, item).err().map(|e| e.to_string())
}

fn request(project: &Project, dir: &Path, item: &Item, kind: Kind) -> Result<Option<Request>> {
    let Content::Video { media, src_in, speed, .. } = &item.content else { return Ok(None) };
    let morph = match kind {
        Kind::Flow if speed.interpolation != Interpolation::Flow => return Ok(None),
        Kind::Morph => {
            let Some(d) = morph_window(item) else { return Ok(None) };
            Some((morph_from(project, item)?, d))
        }
        Kind::Flow => None,
    };
    let source = crate::export::video_path(project, dir, media, false).with_context(|| format!("unknown media {media}"))?;
    // ponytail: the viewer's first flow or morph frame indexes the whole original on the render thread;
    // move planning to the preview probe thread if long sources stall it.
    let index = plastic_media::probe::pts_index_cached(&source)?;
    let fps = project.canvas.fps;
    let first = item.start.frame_ceil(fps);
    let shown = |speed, src_in, start, end, t| index.nearest(motion::source_time(speed, src_in, start, end, t));
    let frames: Vec<_> = match morph {
        None => {
            (first..=item.end.frame_ceil(fps)).map(|j| {
                let t = Time::of_frame(j, fps).min(item.end);
                let at = motion::source_time(*speed, *src_in, item.start, item.end, t);
                let (a, b, phase) = bracket(&index, at);
                Pick { a, b, phase }
            }).collect()
        }
        Some((prev, d)) => {
            let Content::Video { src_in: prev_in, speed: prev_speed, .. } = &prev.content else { return Ok(None) };
            let last = Time::of_frame(prev.end.frame_ceil(fps).saturating_sub(1), fps).max(prev.start);
            let a = shown(*prev_speed, *prev_in, prev.start, prev.end, last);
            let b = shown(*speed, *src_in, item.start, item.end, (item.start + d).min(item.end));
            let step = Time::of_frame(1, fps);
            (first..(item.start + d).frame_ceil(fps)).map(|j| {
                let phase = ((Time::of_frame(j, fps) - item.start + step).0 as f64 / (d + step).0 as f64) as f32;
                if a == b { Pick { a, b, phase: 0.0 } } else { Pick { a, b, phase } }
            }).collect()
        }
    };
    Ok((!frames.is_empty()).then_some(Request { source, fps, frames }))
}

/// Builds every flow and morph-cut intermediate that output frames `range` show and that is not
/// cached yet. Returns how many it built. Export calls this before its first frame.
pub fn prerender(project: &Project, dir: &Path, range: std::ops::Range<u64>, cancel: &Cancel) -> Result<usize> {
    let fps = project.canvas.fps;
    let (from, to) = (Time::of_frame(range.start, fps), Time::of_frame(range.end, fps));
    let mut built = 0;
    for track in project.tracks.iter().filter(|t| t.visible && t.kind == TrackKind::Video) {
        for item in track.items.iter().filter(|i| !i.hidden && i.start < to && i.end > from) {
            built += build(project, dir, item, cancel)?;
        }
    }
    Ok(built)
}

/// `prerender` for one item, after a command changes its retiming.
pub fn prerender_item(project: &Project, dir: &Path, id: &str, cancel: &Cancel) -> Result<usize> {
    let (ti, ii) = plastic_core::ops::find(project, id).with_context(|| format!("unknown clip {id}"))?;
    build(project, dir, &project.tracks[ti].items[ii], cancel)
}

fn build(project: &Project, dir: &Path, item: &Item, cancel: &Cancel) -> Result<usize> {
    let mut built = 0;
    for kind in [Kind::Morph, Kind::Flow] {
        cancel.check()?;
        if let Some(request) = request(project, dir, item, kind)?
            && request.cached(dir).is_none()
        {
            request.build(dir, cancel)?;
            built += 1;
        }
    }
    Ok(built)
}

#[cfg(test)]
mod tests {
    use super::*;
    use plastic_core::model::Look;

    #[test]
    fn review_retime_prepass_leaves_plain_media_to_the_renderer() {
        let project: Project = serde_json::from_value(serde_json::json!({
            "id": "p", "name": "p",
            "canvas": {"width": 16, "height": 16, "fps": 30, "sample_rate": 48000},
            "media": {},
            "tracks": [{"id": "v", "name": "v", "kind": "video", "visible": true, "muted": false, "items": [{
                "id": "clip", "name": "clip", "start": 0, "end": "1s",
                "type": "video", "media": "offline", "src_in": 0, "look": Look::default()
            }]}]
        })).unwrap();
        assert_eq!(prerender(&project, &std::env::temp_dir(), 0..30, &Cancel::new()).unwrap(), 0);
    }

    #[test]
    fn review_flow_samples_the_first_visible_timeline_frame() {
        let out = std::env::temp_dir().join(format!("plastic-flow-clock-{}.mp4", std::process::id()));
        struct Video(PathBuf);
        impl Drop for Video {
            fn drop(&mut self) { let _ = std::fs::remove_file(&self.0); }
        }
        let video = Video(out);
        let encoded = std::process::Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-y", "-f", "lavfi", "-i", "color=s=16x16:r=10:d=0.3", "-c:v", "libx264", "-bf", "0"])
            .arg(&video.0).output().unwrap();
        assert!(encoded.status.success(), "{}", String::from_utf8_lossy(&encoded.stderr));
        let project: Project = serde_json::from_value(serde_json::json!({
            "id": "p", "name": "p",
            "canvas": {"width": 16, "height": 16, "fps": 10, "sample_rate": 48000},
            "media": {"v":{"name":"v", "path":video.0, "type":"video", "width":16, "height":16, "duration":"0.3s", "has_audio":false}},
            "tracks": []
        })).unwrap();
        let item: Item = serde_json::from_value(serde_json::json!({
            "id": "clip", "name": "clip", "start": "0.05s", "end": "0.25s", "type":"video",
            "media": "v", "src_in": "0.075s", "look": Look::default(),
            "speed": {"rate": 0.5, "interpolation":"flow"}
        })).unwrap();
        let plan = request(&project, &std::env::temp_dir(), &item, Kind::Flow).unwrap().unwrap();
        assert_eq!(plan.frames[0], Pick { a: 1, b: 2, phase: 0.0 });
        assert_eq!(plan.frames[1], Pick { a: 1, b: 2, phase: 0.5 });
    }
}

use super::{Clip, anchored_words, ripple, signal::SourceSignal, source_transcript, word_sources, word_token};
use crate::inspect::Finding;
use plastic_core::model::{Content, Crop, Gain, Item, Look, MediaKind, Project, Speed, TrackKind, Transform, TransformAnchor};
use plastic_core::motion::{animate, source_span};
use plastic_core::ops;
use plastic_core::time::Time;
use serde::Serialize;
use std::collections::{BTreeMap, HashSet};
use std::ops::Range;
use std::path::Path;

const MAX_FLASH_MS: i64 = 300;
const QUIET_DBFS: f64 = -50.0;
const SPEECH_PEAK_DBFS: f64 = -42.0;

#[derive(Clone, Copy, PartialEq)]
struct Framing(Transform, Option<TransformAnchor>, Crop, f32);

impl Framing {
    fn base(look: &Look) -> Self {
        Self(look.transform, look.anchor, look.crop, look.radius_px)
    }

    fn at(look: &Look, local: Time) -> Self {
        let frame = animate(look, local);
        Self(Transform { x: frame.x, y: frame.y, scale: frame.scale, rotation: frame.rotation, ..look.transform },
            look.anchor, look.crop, frame.radius)
    }
}

#[derive(Clone)]
enum Action {
    RippleDelete,
    CopyFollowing { item: String },
}

#[derive(Clone, Serialize)]
pub(crate) struct PictureFlash {
    item: String,
    timeline_from: f64,
    timeline_to: f64,
    duration: f64,
    reason: &'static str,
    fix: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    kept_reason: Option<&'static str>,
    #[serde(skip)]
    span: Range<Time>,
    #[serde(skip)]
    action: Action,
}

impl PictureFlash {
    pub(crate) fn finding(&self) -> Finding {
        Finding {
            severity: "warning",
            item: Some(self.item.clone()),
            message: format!("{} at {:.3}–{:.3}s ({:.3}s)", self.reason, self.timeline_from, self.timeline_to, self.duration),
            fix: self.kept_reason.map_or_else(|| self.fix.to_owned(), |why| format!("Review manually: {why}.")),
        }
    }
}

#[derive(Serialize)]
pub(crate) struct FixedPictureFlash {
    #[serde(flatten)]
    flash: PictureFlash,
    pub ripple_seconds: f64,
}

struct Video<'a> {
    item: &'a Item,
    media: &'a str,
    src_in: Time,
    speed: Speed,
    look: &'a Look,
}

impl<'a> Video<'a> {
    fn new(item: &'a Item) -> Option<Self> {
        let Content::Video { media, src_in, speed, look, .. } = &item.content else { return None };
        Some(Self { item, media, src_in: *src_in, speed: *speed, look })
    }

    fn source_span(&self) -> (Time, Time) {
        source_span(self.speed, self.src_in, self.item.start, self.item.end, (self.item.start, self.item.end))
    }

    fn end_framing(&self) -> Framing {
        Framing::at(self.look, self.item.end - self.item.start)
    }

    fn continues_into(&self, right: &Self, project: &Project) -> bool {
        if self.speed.reverse != right.speed.reverse || !ripple::same_recording(project, self.media, right.media) {
            return false;
        }
        let (left_start, left_end) = self.source_span();
        let (right_start, right_end) = right.source_span();
        let delta = if self.speed.reverse { left_start - right_end } else { left_end - right_start };
        delta.0.abs() <= Time::from_millis(1).0
    }
}

pub(super) fn blocked_ripple(project: &Project, is_removed: impl Fn(&str) -> bool, span: &Range<Time>) -> Option<&'static str> {
    if ripple::changes_locked_track(project, span.start) {
        return Some("the ripple would change a locked track");
    }
    for item in project.tracks.iter().flat_map(|track| &track.items) {
        if let Some((binding, _)) = item.bound_matte() {
            if is_removed(&binding.clip) {
                return Some("the clip has a bound matte");
            }
            continue;
        }
        if is_removed(&item.id) || !crate::timeline_scope::overlaps(span, item) {
            continue;
        }
        if !matches!(item.content, Content::Code { .. } | Content::Image { .. } | Content::Text { .. } | Content::Caption { .. })
            || (span.start <= item.start && item.end <= span.end)
        {
            return Some("the ripple would cut another clip");
        }
        if let Content::Code { look, .. } | Content::Image { look, .. } | Content::Text { look, .. } = &item.content
            && (look.transition_in.is_some() || look.transition_out.is_some())
        {
            return Some("the ripple would split a graphic with a transition");
        }
        if let Content::Caption { words, style, .. } = &item.content
            && words.iter().chain(style.segments.iter().flat_map(|s| &s.words)).any(|word| {
                word.start < word.end && item.start + word.start < span.end && span.start < item.start + word.end
            })
        {
            return Some("the ripple would change a timed caption word");
        }
    }
    None
}

struct FlashAudio<'a> {
    project: &'a Project,
    dir: &'a Path,
    words: Vec<crate::Heard>,
    legacy: BTreeMap<&'a str, &'a str>,
    signals: BTreeMap<std::path::PathBuf, anyhow::Result<SourceSignal>>,
    ramped: std::collections::BTreeSet<String>,
}

impl FlashAudio<'_> {
    fn quiet(&mut self, video: &Video<'_>, track: usize) -> Option<bool> {
        let media = video.item.content.audio_source_override().unwrap_or(video.media);
        let Ok(rate) = video.speed.constant(&video.item.id).map(f64::from) else {
            self.ramped.insert(video.item.id.clone());
            return None;
        };
        let clip = Clip {
            item: video.item, track, media, source_in: video.src_in.secs(),
            rate: if rate.is_finite() && rate > 0.0 { rate } else { 1.0 },
            gain: Gain::UNITY, locked: self.project.tracks[track].locked,
        };
        let (from, to) = if video.speed.reverse {
            let (from, to) = video.source_span();
            (from.secs(), to.secs())
        } else {
            (clip.source_in, clip.source_at(video.item.end.secs()))
        };
        let ids = word_sources(self.project, &self.legacy, &clip);
        if anchored_words(&self.words, &ids).any(|(word, start, end)| {
            start < to && from < end && !word_token(&word.text).is_empty()
        }) {
            return None;
        }
        match &self.project.media.get(media)?.kind {
            MediaKind::Video { has_audio: false, .. } => Some(true),
            MediaKind::Audio { .. } | MediaKind::Video { has_audio: true, .. } => {
                let path = self.project.media_path(self.dir, media)?;
                let signal = self.signals.entry(path.clone()).or_insert_with(|| SourceSignal::open(path)).as_ref().ok()?;
                let (avg, peak) = signal.window_dbfs(from, to).ok()??;
                (peak < SPEECH_PEAK_DBFS && !signal.has_fragment_energy(peak)).then_some(avg < QUIET_DBFS)
            }
            _ => None,
        }
    }
}

fn animated(video: &Video<'_>) -> bool {
    !video.look.keyframes.is_empty() || video.look.transition_in.is_some() || video.look.transition_out.is_some()
}

fn flash(video: &Video<'_>, action: Action, kept_reason: Option<&'static str>) -> PictureFlash {
    let (reason, fix) = match action {
        Action::RippleDelete => ("silent picture flash", "Ripple-delete the short clip."),
        Action::CopyFollowing { .. } => ("framing pop", "Copy the following clip's transform, crop, and corner radius."),
    };
    let span = video.item.start..video.item.end;
    PictureFlash {
        item: video.item.id.clone(), timeline_from: span.start.secs(),
        timeline_to: span.end.secs(), duration: (span.end - span.start).secs(),
        reason, fix, kept_reason, span, action,
    }
}

/// The picture flashes in `range`, and a warning for each candidate clip skipped for a speed ramp.
pub(crate) fn scan(project: &Project, dir: &Path, range: Option<&Range<Time>>) -> (Vec<PictureFlash>, Vec<Finding>) {
    let mut found = Vec::new();
    let mut audio = FlashAudio {
        project, dir, words: source_transcript(dir, project),
        legacy: crate::legacy_stem_sources_for(project, &["dialogue", "deecho", "compressed"]),
        signals: BTreeMap::new(),
        ramped: Default::default(),
    };
    let max = Time::from_millis(MAX_FLASH_MS);
    let in_scope = |video: &Video<'_>| range.is_none_or(|range| range.contains(&video.item.start));
    for (ti, track) in project.tracks.iter().enumerate().filter(|(_, track)| {
        track.visible && matches!(track.kind, TrackKind::Video | TrackKind::Layout)
    }) {
        let mut items: Vec<_> = track.items.iter().filter(|item| {
            !item.hidden && item.start < item.end && item.bound_matte().is_none()
        }).collect();
        items.sort_unstable_by_key(|item| (item.start, item.end, &item.id));
        let videos: Vec<_> = items.into_iter().map(Video::new).collect();
        let short = |video: &Video<'_>| video.item.end - video.item.start < max;
        let cut = |left: &Video<'_>, right: &Video<'_>| left.item.end == right.item.start;
        let runs = videos.chunk_by(|left, right| left.as_ref().zip(right.as_ref()).is_some_and(|(left, right)| {
            short(left) && short(right) && cut(left, right) && left.continues_into(right, project)
        }));
        let mut offset = 0;
        for run in runs {
            let start = offset;
            offset += run.len();
            let Some(first) = run[0].as_ref().filter(|video| short(video)) else { continue };
            let Some(last) = run.last().and_then(Option::as_ref) else { continue };
            let before = start.checked_sub(1).and_then(|i| videos[i].as_ref()).filter(|left| cut(left, first));
            let after = videos.get(offset).and_then(Option::as_ref).filter(|right| cut(last, right));
            let span = first.item.start..last.item.end;

            let isolated = span.end - span.start < max
                && ((start == 0 && span.start == Time::ZERO)
                    || before.is_some_and(|left| !left.continues_into(first, project)))
                && after.is_some_and(|right| !last.continues_into(right, project));
            if isolated && run.iter().flatten().any(in_scope)
                && run.iter().flatten().all(|video| audio.quiet(video, ti) == Some(true))
            {
                let kept = if !run.iter().flatten().all(in_scope) {
                    Some("the range does not include the whole flash")
                } else if track.locked {
                    Some("the clip's track is locked")
                } else if run.iter().flatten().any(animated) {
                    Some("the flash has keyframes or a transition")
                } else {
                    blocked_ripple(project, |id| run.iter().flatten().any(|video| video.item.id == id), &span)
                };
                found.extend(run.iter().flatten().filter(|video| in_scope(video))
                    .map(|video| flash(video, Action::RippleDelete, kept)));
                continue;
            }

            for (i, video) in run.iter().flatten().enumerate().filter(|(_, video)| in_scope(video)) {
                let i = start + i;
                let Some(left) = i.checked_sub(1).and_then(|i| videos[i].as_ref()).filter(|left| cut(left, video)) else { continue };
                let Some(right) = videos.get(i + 1).and_then(Option::as_ref).filter(|right| cut(video, right)) else { continue };
                let from_left = left.continues_into(video, project);
                let into_right = video.continues_into(right, project);
                let base = Framing::base(video.look);
                if (from_left && into_right)
                    || (from_left && base == Framing::base(left.look))
                    || (into_right && base == Framing::base(right.look))
                {
                    continue;
                }
                if left.end_framing() == Framing::at(video.look, Time::ZERO)
                    || video.end_framing() == Framing::at(right.look, Time::ZERO)
                    || audio.quiet(video, ti).is_none()
                {
                    continue;
                }
                let kept = if track.locked {
                    Some("the clip's track is locked")
                } else if animated(video) {
                    Some("the clip has keyframes or a transition")
                } else if right.look.transition_in.is_some() {
                    Some("the following clip starts with a transition")
                } else {
                    None
                };
                found.push(flash(video, Action::CopyFollowing { item: right.item.id.clone() }, kept));
            }
        }
    }
    found.sort_unstable_by(|a, b| (a.span.start, &a.item).cmp(&(b.span.start, &b.item)));
    let removable: Vec<_> = found.iter().enumerate().filter_map(|(i, flash)| {
        (flash.kept_reason.is_none() && matches!(flash.action, Action::RippleDelete)).then_some((i, flash.span.clone()))
    }).collect();
    for group in removable.chunk_by(|(_, a), (_, b)| a.end == b.start).filter(|group| group.len() > 1) {
        let span = group[0].1.start..group[group.len() - 1].1.end;
        if let Some(reason) = blocked_ripple(project, |id| group.iter().any(|(i, _)| found[*i].item == id), &span) {
            for &(i, _) in group {
                found[i].kept_reason = Some(reason);
            }
        }
    }
    let skipped = audio.ramped.iter().map(|id| super::ramp_skipped(id, "the picture flash check")).collect();
    (found, skipped)
}

pub(super) fn repair(project: &mut Project, flashes: &[PictureFlash], export_fps: Option<u32>, ripples: &mut Vec<(Time, Time)>) -> Vec<FixedPictureFlash> {
    let mut fixed = Vec::new();
    let mut pending_snap = None;
    let deletes: Vec<_> = flashes.iter().filter(|flash| {
        flash.kept_reason.is_none() && matches!(flash.action, Action::RippleDelete)
    }).collect();
    if !deletes.is_empty() {
        let mut staged = project.clone();
        let cuts: Vec<_> = deletes.iter().map(|flash| (flash.span.start, flash.span.end)).collect();
        if ripple::delete_ranges(project, &mut staged, cuts.clone()).is_ok() {
            let removed: HashSet<_> = deletes.iter().map(|flash| flash.item.as_str()).collect();
            if ripple::preserve_uncut_items(project, &mut staged, &cuts, |id| removed.contains(id)) {
                pending_snap = Some((std::mem::replace(project, staged), cuts, removed));
                let mut removed = Time::ZERO;
                for flash in deletes {
                    let duration = flash.span.end - flash.span.start;
                    ripples.push((flash.span.start - removed, Time::ZERO - duration));
                    removed = removed + duration;
                    fixed.push(FixedPictureFlash { flash: flash.clone(), ripple_seconds: -duration.secs() });
                }
            }
        }
    }
    for flash in flashes.iter().rev().filter(|flash| flash.kept_reason.is_none()) {
        let Action::CopyFollowing { item } = &flash.action else { continue };
        let Some((track, index)) = ops::find(project, item) else { continue };
        let Content::Video { look: following, .. } = &project.tracks[track].items[index].content else { continue };
        let Framing(transform, anchor, crop, radius) = if following.keyframes.is_empty() {
            Framing::base(following)
        } else {
            Framing::at(following, Time::ZERO)
        };
        let Some((track, index)) = ops::find(project, &flash.item) else { continue };
        let Content::Video { look, .. } = &mut project.tracks[track].items[index].content else { continue };
        (look.transform, look.anchor, look.crop, look.radius_px) = (transform, anchor, crop, radius);
        fixed.push(FixedPictureFlash { flash: flash.clone(), ripple_seconds: 0.0 });
    }
    if let Some((original, cuts, removed)) = pending_snap {
        let fps = export_fps.unwrap_or(project.canvas.fps);
        ripple::snap_graphic_ends(&original, project, &cuts, &removed, fps);
    }
    fixed.sort_unstable_by(|a, b| (a.flash.span.start, &a.flash.item).cmp(&(b.flash.span.start, &b.flash.item)));
    fixed
}

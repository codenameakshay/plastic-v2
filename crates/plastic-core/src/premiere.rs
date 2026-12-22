//! Import Premiere's native, object-reference project graph without running Premiere.

use crate::model::{
    BlendMode, Canvas, Content, Crop, Easing, Gain, Item, KeyProp, Keyframe, KeyframeTrack, Look, Media,
    MediaKind, Project, Speed, Track, TrackKind, Transition,
};
use crate::time::Time;
use anyhow::{Context, Result, bail, ensure};
use flate2::read::MultiGzDecoder;
use roxmltree::{Document, Node, ParsingOptions};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::File;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};

const XML_LIMIT: u64 = 64 * 1024 * 1024;
const XML_NODES: u32 = 1_000_000;
const MAX_FRAME_SIDE: u32 = 8192;
const TICKS_PER_SECOND: i128 = 254_016_000_000;
const ADOBE_BLUR: &str = "AE.ADBE Gaussian Blur 2";
const IMPACT_BLUR: &str = "AE.Impact_Blur_FX";
const UNITY_VOLUME: f64 = 0.177_827_939_391;
type Xml<'a, 'input> = Node<'a, 'input>;

#[derive(Debug, Serialize)]
pub struct Issue {
    pub item: String,
    pub detail: String,
    pub skipped: bool,
}

pub struct Import {
    pub project: Project,
    pub sequence_id: String,
    pub issues: Vec<Issue>,
}

pub fn read(path: &Path, sequence: Option<&str>) -> Result<Import> {
    let path = path
        .canonicalize()
        .with_context(|| format!("open Premiere project {}", path.display()))?;
    let xml = read_xml(&path, XML_LIMIT)?;
    parse(
        &xml,
        path.parent()
            .context("Premiere project has no parent directory")?,
        sequence,
    )
}

fn read_xml(path: &Path, limit: u64) -> Result<String> {
    let metadata = path.metadata()?;
    ensure!(metadata.is_file(), "Premiere project must be a file");
    ensure!(
        metadata.len() <= limit,
        "Premiere file exceeds {limit} bytes"
    );
    let mut file = BufReader::new(File::open(path)?.take(limit + 1));
    let mut xml = String::new();
    if file.fill_buf()?.starts_with(&[0x1f, 0x8b]) {
        MultiGzDecoder::new(file)
            .take(limit + 1)
            .read_to_string(&mut xml)?;
    } else {
        file.read_to_string(&mut xml)?;
    }
    ensure!(
        xml.len() as u64 <= limit,
        "Premiere XML exceeds {limit} bytes"
    );
    Ok(xml)
}

fn parse(xml: &str, directory: &Path, sequence: Option<&str>) -> Result<Import> {
    let tree = Document::parse_with_options(
        xml.trim_start_matches('\u{feff}'),
        ParsingOptions {
            allow_dtd: false,
            nodes_limit: XML_NODES,
        },
    )
    .context("parse Premiere XML")?;
    let root = tree.root_element();
    ensure!(
        tag(root) == "PremiereData",
        "expected a native PremiereData project"
    );
    let graph = Graph::new(root)?;
    let sequences: Vec<_> = elements(root)
        .filter(|n| {
            tag(*n) == "Sequence" && object_key(*n).is_some() && value(*n, "Name").is_some()
        })
        .collect();
    ensure!(
        !sequences.is_empty(),
        "Premiere project contains no named sequences"
    );
    let (mut groups, mut tracks, mut clips) = (HashSet::new(), HashSet::new(), HashSet::new());
    let nested: HashSet<_> = sequences
        .iter()
        .copied()
        .flat_map(|seq| graph.groups(seq))
        .filter(|n| groups.insert(n.id()))
        .flat_map(|group| {
            down(group, &["TrackGroup", "Tracks"])
                .into_iter()
                .flat_map(elements)
        })
        .filter_map(|r| graph.resolve(r))
        .filter(|n| tracks.insert(n.id()))
        .flat_map(|track| {
            down(track, &["ClipTrack", "ClipItems", "TrackItems"])
                .into_iter()
                .flat_map(elements)
        })
        .filter_map(|r| graph.resolve(r))
        .filter(|n| clips.insert(n.id()))
        .filter_map(|row| graph.at(row, &["ClipTrackItem", "SubClip"]))
        .filter_map(|subclip| graph.at(subclip, &["Clip"]))
        .filter_map(|clip| graph.at(clip, &["Clip", "Source"]))
        .filter(|n| matches!(tag(*n), "VideoSequenceSource" | "AudioSequenceSource"))
        .filter_map(|n| down(n, &["SequenceSource", "Sequence"]))
        .filter_map(|r| graph.resolve(r))
        .filter_map(object_key)
        .collect();
    let top: Vec<_> = sequences
        .iter()
        .copied()
        .filter(|n| !nested.contains(object_key(*n).unwrap()))
        .collect();
    let chosen = if let Some(query) = sequence {
        let exact_id = sequences
            .iter()
            .copied()
            .find(|n| object_key(*n) == Some(query));
        if let Some(node) = exact_id {
            node
        } else {
            let matches: Vec<_> = sequences
                .iter()
                .copied()
                .filter(|n| value(*n, "Name").is_some_and(|name| name.eq_ignore_ascii_case(query)))
                .collect();
            ensure!(
                matches.len() == 1,
                "sequence {query:?} is missing or ambiguous; available: {}",
                names(&sequences)
            );
            matches[0]
        }
    } else {
        ensure!(
            top.len() == 1,
            "choose --sequence; available: {}",
            names(if top.is_empty() { &sequences } else { &top })
        );
        top[0]
    };
    Importer::new(&graph, chosen, directory)?.convert(chosen)
}

fn names(sequences: &[Xml<'_, '_>]) -> String {
    sequences
        .iter()
        .map(|n| {
            format!(
                "{} ({})",
                value(*n, "Name").unwrap(),
                object_key(*n).unwrap()
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn tag<'a, 'input>(node: Xml<'a, 'input>) -> &'input str {
    node.tag_name().name()
}

fn elements<'a, 'input>(node: Xml<'a, 'input>) -> impl Iterator<Item = Xml<'a, 'input>> {
    node.children().filter(Node::is_element)
}

fn down<'a, 'input>(mut node: Xml<'a, 'input>, names: &[&str]) -> Option<Xml<'a, 'input>> {
    for name in names {
        node = elements(node).find(|n| tag(*n) == *name)?;
    }
    Some(node)
}

fn value<'a, 'input>(node: Xml<'a, 'input>, name: &str) -> Option<&'a str> {
    down(node, &[name])?
        .text()
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn object_key<'a, 'input>(node: Xml<'a, 'input>) -> Option<&'a str> {
    node.attribute("ObjectUID")
        .or_else(|| node.attribute("ObjectID"))
}

fn flag(node: Xml<'_, '_>, name: &str) -> bool {
    matches!(value(node, name), Some("true" | "1"))
}

fn time(raw: &str) -> Option<Time> {
    let ticks = raw.parse::<i128>().ok()?;
    let denominator = TICKS_PER_SECOND / i128::from(crate::time::FLICKS_PER_SEC);
    let rounded = ticks.checked_add(denominator / 2)?.div_euclid(denominator);
    i64::try_from(rounded).ok().map(Time)
}

fn timing(node: Xml<'_, '_>, key: &str) -> Option<Time> {
    value(node, key).and_then(time)
}

fn optional_timing(node: Xml<'_, '_>, key: &str) -> Result<Option<Time>> {
    down(node, &[key])
        .map(|n| {
            n.text()
                .and_then(|text| time(text.trim()))
                .with_context(|| format!("invalid Premiere {key}"))
        })
        .transpose()
}

fn positive(node: Xml<'_, '_>, key: &str) -> Option<Time> {
    timing(node, key).filter(|t| *t > Time::ZERO)
}

struct Graph<'a, 'input> {
    ids: HashMap<&'a str, Xml<'a, 'input>>,
    uids: HashMap<&'a str, Xml<'a, 'input>>,
}

impl<'a, 'input> Graph<'a, 'input> {
    fn new(root: Xml<'a, 'input>) -> Result<Self> {
        let mut result = Self {
            ids: HashMap::new(),
            uids: HashMap::new(),
        };
        for record in elements(root) {
            for (name, map) in [
                ("ObjectID", &mut result.ids),
                ("ObjectUID", &mut result.uids),
            ] {
                if let Some(key) = record.attribute(name) {
                    ensure!(
                        !key.is_empty() && map.insert(key, record).is_none(),
                        "duplicate or empty {name} {key:?}"
                    );
                }
            }
        }
        Ok(result)
    }

    fn resolve(&self, reference: Xml<'a, 'input>) -> Option<Xml<'a, 'input>> {
        match (
            reference.attribute("ObjectRef"),
            reference.attribute("ObjectURef"),
        ) {
            (Some(id), None) => self.ids.get(id).copied(),
            (None, Some(uid)) => self.uids.get(uid).copied(),
            _ => None,
        }
    }

    fn at(&self, root: Xml<'a, 'input>, path: &[&str]) -> Option<Xml<'a, 'input>> {
        self.resolve(down(root, path)?)
    }

    fn groups(&self, sequence: Xml<'a, 'input>) -> impl Iterator<Item = Xml<'a, 'input>> {
        down(sequence, &["TrackGroups"])
            .into_iter()
            .flat_map(elements)
            .filter_map(|pair| self.at(pair, &["Second"]))
    }
}

fn dimensions(node: Xml<'_, '_>) -> Option<(u32, u32)> {
    let data = value(node, "FrameRect")?
        .split(',')
        .map(str::trim)
        .map(str::parse::<i32>)
        .collect::<std::result::Result<Vec<_>, _>>()
        .ok()?;
    let &[x0, y0, x1, y1] = data.as_slice() else {
        return None;
    };
    let w = u32::try_from(x1.checked_sub(x0)?).ok()?;
    let h = u32::try_from(y1.checked_sub(y0)?).ok()?;
    ((1..=MAX_FRAME_SIDE).contains(&w) && (1..=MAX_FRAME_SIDE).contains(&h)).then_some((w, h))
}

fn local_path(media: Xml<'_, '_>, directory: &Path) -> Result<PathBuf> {
    let absolute = ["ActualMediaFilePath", "FilePath"]
        .iter()
        .filter_map(|name| value(media, name))
        .map(PathBuf::from)
        .filter(|path| path.is_absolute());
    let relative = elements(media)
        .filter(|n| tag(*n) == "RelativePath")
        .filter_map(|n| n.text())
        .map(|p| p.trim().replace('\\', "/"))
        .filter(|p| !p.is_empty() && !p.contains(':'))
        .map(PathBuf::from)
        .filter(|p| p.is_relative())
        .map(|p| directory.join(p));
    let mut candidates = absolute.chain(relative).peekable();
    let first = candidates
        .peek()
        .cloned()
        .context("generator or source without a local media path")?;
    candidates
        .find(|p| p.is_file())
        .with_context(|| format!("missing media {}", first.display()))
}

struct Importer<'g, 'a, 'input> {
    graph: &'g Graph<'a, 'input>,
    directory: &'g Path,
    media_keys: HashMap<(PathBuf, &'static str), String>,
    result: Import,
    next_item: usize,
    component_budget: usize,
    frame_period: Time,
}

impl<'g, 'a, 'input> Importer<'g, 'a, 'input> {
    fn new(
        graph: &'g Graph<'a, 'input>,
        sequence: Xml<'a, 'input>,
        directory: &'g Path,
    ) -> Result<Self> {
        let name = value(sequence, "Name").context("missing sequence name")?;
        let id = object_key(sequence).context("missing sequence id")?;
        let vg = graph
            .groups(sequence)
            .find(|n| tag(*n) == "VideoTrackGroup")
            .context("sequence lacks a video track group")?;
        let (width, height) =
            dimensions(vg).context("invalid or missing Premiere sequence dimensions")?;
        let frame = down(vg, &["TrackGroup"])
            .and_then(|n| value(n, "FrameRate"))
            .and_then(|s| s.parse::<i128>().ok())
            .filter(|n| *n > 0)
            .context("invalid Premiere sequence frame period")?;
        let exact = TICKS_PER_SECOND as f64 / frame as f64;
        let fps = [24, 25, 30, 50, 60]
            .into_iter()
            .min_by(|a, b| {
                (f64::from(*a) - exact)
                    .abs()
                    .total_cmp(&(f64::from(*b) - exact).abs())
            })
            .unwrap();
        let mut issues = Vec::new();
        if TICKS_PER_SECOND % frame != 0 || TICKS_PER_SECOND / frame != i128::from(fps) {
            issues.push(Issue { item: name.into(), detail: format!("Premiere frame rate {exact:.3} mapped to {fps}; timeline and trim times are unchanged"), skipped: false });
        }
        Ok(Self {
            graph,
            directory,
            media_keys: HashMap::new(),
            next_item: 1,
            component_budget: XML_NODES as usize,
            frame_period: time(&frame.to_string()).context("Premiere sequence frame period is out of range")?,
            result: Import {
                sequence_id: id.into(),
                issues,
                project: Project {
                    id: format!("premiere-{id}"),
                    name: name.into(),
                    canvas: Canvas {
                        width,
                        height,
                        fps,
                        sample_rate: 48_000,
                    },
                    tracks: Vec::new(),
                    media: BTreeMap::new(),
                    markers: Vec::new(),
                    provenance: None,
                },
            },
        })
    }

    fn issue(&mut self, item: &str, detail: impl Into<String>, skipped: bool) {
        self.result.issues.push(Issue {
            item: item.into(),
            detail: detail.into(),
            skipped,
        });
    }

    fn convert(mut self, sequence: Xml<'a, 'input>) -> Result<Import> {
        let mut seen_group_kinds = HashSet::new();
        for pair in down(sequence, &["TrackGroups"])
            .into_iter()
            .flat_map(elements)
        {
            match self.graph.at(pair, &["Second"]).map(tag) {
                Some(kind @ ("VideoTrackGroup" | "AudioTrackGroup"))
                    if seen_group_kinds.insert(kind) => {}
                Some(kind) => self.issue(
                    "sequence",
                    format!("unsupported or extra track group {kind}"),
                    true,
                ),
                None => self.issue("sequence", "dangling track group reference", true),
            }
        }
        let mut seen_tracks = HashSet::new();
        let mut seen_clips = HashSet::new();
        for kind in [TrackKind::Video, TrackKind::Audio] {
            let wanted = if kind == TrackKind::Video {
                "VideoTrackGroup"
            } else {
                "AudioTrackGroup"
            };
            let Some(group) = self.graph.groups(sequence).find(|n| tag(*n) == wanted) else {
                continue;
            };
            let mut tracks: Vec<_> = down(group, &["TrackGroup", "Tracks"])
                .into_iter()
                .flat_map(elements)
                .enumerate()
                .filter_map(|(i, r)| match self.graph.resolve(r) {
                    Some(n) if seen_tracks.insert(n.id()) => Some((
                        down(n, &["ClipTrack", "Track"])
                            .and_then(|t| value(t, "Index"))
                            .and_then(|n| n.parse::<usize>().ok())
                            .unwrap_or(i),
                        n,
                    )),
                    Some(_) => {
                        self.issue(wanted, "duplicate track reference", true);
                        None
                    }
                    None => {
                        self.issue(wanted, "dangling track reference", true);
                        None
                    }
                })
                .collect();
            tracks.sort_by_key(|(i, _)| *i);
            if kind == TrackKind::Video {
                tracks.reverse();
            }
            for (index, node) in tracks {
                let track = down(node, &["ClipTrack", "Track"]).unwrap_or(node);
                let muted = flag(track, "IsMuted");
                let label = if kind == TrackKind::Video { "V" } else { "A" };
                let name = value(track, "Name").map_or_else(
                    || format!("{label}{}", index.saturating_add(1)),
                    str::to_owned,
                );
                let mut items = Vec::new();
                let mut transitions = HashSet::new();
                for r in down(node, &["ClipTrack", "ClipItems", "TrackItems"])
                    .into_iter()
                    .flat_map(elements)
                {
                    match self.graph.resolve(r) {
                        Some(record) if seen_clips.insert(record.id()) => match self
                            .clip(record, kind)
                        {
                            Ok(item) => {
                                if let Some(row) = down(record, &["ClipTrackItem"]) {
                                    for key in ["HeadTransition", "TailTransition"] {
                                        if let Some(transition) = self.graph.at(row, &[key]) {
                                            transitions.insert(transition.id());
                                        }
                                    }
                                }
                                items.push(item);
                            }
                            Err(e) => {
                                let label = self
                                    .graph
                                    .at(record, &["ClipTrackItem", "SubClip"])
                                    .and_then(|n| value(n, "Name"))
                                    .unwrap_or_else(|| object_key(record).unwrap_or(tag(record)));
                                self.issue(label, format!("{e:#}"), true);
                            }
                        },
                        Some(_) => self.issue(&name, "duplicate clip reference", true),
                        None => self.issue(&name, "dangling clip reference", true),
                    }
                }
                if let Some(container) = down(node, &["ClipTrack", "TransitionItems"]) {
                    for reference in elements(down(container, &["TrackItems"]).unwrap_or(container))
                    {
                        match self.graph.resolve(reference) {
                            Some(record) if !transitions.contains(&record.id()) => {
                                let id = object_key(record).unwrap_or(tag(record));
                                self.issue(&name, format!("unattached transition {id}"), true);
                            }
                            None => self.issue(&name, "dangling track transition reference", true),
                            _ => {}
                        }
                    }
                }
                items.sort_by_key(|i| i.start);
                self.result.project.tracks.push(Track {
                    unsupported: Default::default(),
                    id: format!("premiere-track-{}", self.result.project.tracks.len() + 1),
                    name,
                    kind,
                    visible: kind == TrackKind::Audio || !muted,
                    muted: kind == TrackKind::Audio && muted,
                    locked: flag(track, "IsLocked"),
                    solo: false,
                    items,
                });
            }
        }
        let problems = self.result.project.problems();
        ensure!(
            problems.is_empty(),
            "invalid imported project: {}",
            problems.join(", ")
        );
        Ok(self.result)
    }

    fn clip(&mut self, record: Xml<'a, 'input>, kind: TrackKind) -> Result<Item> {
        let expected = if kind == TrackKind::Video {
            "VideoClipTrackItem"
        } else {
            "AudioClipTrackItem"
        };
        ensure!(
            tag(record) == expected,
            "unsupported Premiere item {}",
            tag(record)
        );
        let row = down(record, &["ClipTrackItem"]).context("missing clip track item")?;
        let span = down(row, &["TrackItem"]).context("missing clip timeline span")?;
        let start = optional_timing(span, "Start")?.unwrap_or(Time::ZERO);
        let end = optional_timing(span, "End")?.context("missing clip end")?;
        ensure!(
            start >= Time::ZERO && end > start,
            "invalid clip timeline span"
        );
        let sub = self
            .graph
            .at(row, &["SubClip"])
            .context("missing SubClip record")?;
        let name = value(sub, "Name").unwrap_or("Untitled");
        let entity = self
            .graph
            .at(sub, &["Clip"])
            .context("missing referenced clip")?;
        ensure!(
            matches!(tag(entity), "VideoClip" | "AudioClip"),
            "unsupported Premiere clip {}",
            tag(entity)
        );
        let clip = down(entity, &["Clip"]).context("missing clip data")?;
        let source = self
            .graph
            .at(clip, &["Source"])
            .context("missing clip source")?;
        match tag(source) {
            "VideoMediaSource" | "AudioMediaSource" => {}
            "VideoSequenceSource" | "AudioSequenceSource" => {
                bail!("nested sequences are not imported")
            }
            other => bail!("unsupported Premiere source {other}"),
        }
        let file = self
            .graph
            .at(source, &["MediaSource", "Media"])
            .context("missing Media record")?;
        let path = local_path(file, self.directory)?.canonicalize()?;
        let video = self.graph.at(file, &["VideoStream"]);
        let audio = self.graph.at(file, &["AudioStream"]);
        let picture = video.and_then(dimensions);
        let still = flag(file, "Infinite") || video.is_some_and(|node| flag(node, "IsStill"));
        let duration = end - start;
        let src_in = optional_timing(clip, "InPoint")?.unwrap_or(Time::ZERO);
        ensure!(src_in >= Time::ZERO, "negative source trim");
        let nominal_out = src_in.0.checked_add(duration.0).map(Time);
        let mut src_out = optional_timing(clip, "OutPoint")?.or(nominal_out)
            .context("source trim is out of range")?;
        let retimed = flag(clip, "PlayBackwards")
            || down(clip, &["TimeRemapping"]).is_some()
            || value(clip, "PlaybackSpeed").and_then(|raw| raw.parse::<f64>().ok())
                .is_some_and(|rate| rate.is_finite() && rate > 0.0 && rate != 1.0);
        // A normal Premiere cut can write an OutPoint rounded by a frame.
        if !still && !retimed && src_out > src_in && let Some(nominal_out) = nominal_out
            && src_out.0.abs_diff(nominal_out.0) <= self.frame_period.0.unsigned_abs()
        {
            src_out = nominal_out;
        }
        ensure!(
            still || src_out > src_in,
            "source OutPoint must follow InPoint"
        );
        let mut speed = Speed::default();
        if !still {
            let rate = (src_out - src_in).secs() / duration.secs();
            ensure!(
                rate >= f64::from(f32::MIN_POSITIVE) && rate <= f64::from(f32::MAX),
                "invalid source trim rate"
            );
            speed.rate = rate as f32;
            speed.source_end = Some(src_out);
            if retimed {
                self.issue(name, "retiming or reverse playback is approximated with the trim's constant forward rate", false);
            }
        }
        let components = Components::new(self, row, name)?;
        let hidden = flag(row, "IsMuted");
        let mut imported_keys = Vec::new();
        let content = if kind == TrackKind::Audio {
            let media_duration = audio
                .and_then(|n| positive(n, "Duration"))
                .or_else(|| positive(source, "OriginalDuration"))
                .unwrap_or(src_out)
                .max(src_out);
            let mut gain = Gain::UNITY;
            let level = components
                .param(
                    &["Internal Volume Stereo", "Internal Volume Mono"],
                    "Level",
                    None,
                )
                .and_then(|p| {
                    param_value(p)?
                        .parse::<f32>()
                        .ok()
                        .filter(|x| x.is_finite())
                })
                .unwrap_or(0.177_827_94);
            let boost = value(entity, "Gain")
                .and_then(|x| x.parse::<f32>().ok())
                .filter(|x| x.is_finite())
                .unwrap_or(1.0);
            gain.volume = (level / 0.177_827_94 * boost * 100.0)
                .round()
                .clamp(0.0, 200.0) as u16;
            if components
                .param(
                    &["Internal Volume Stereo", "Internal Volume Mono"],
                    "Mute",
                    None,
                )
                .and_then(param_value)
                .is_some_and(|s| matches!(s, "true" | "1"))
            {
                gain.volume = 0;
            }
            if components.changed_channel_volume(&mut self.component_budget)? {
                self.issue(name, "per-channel volume was not imported", false);
            }
            for (key, incoming) in [("HeadTransition", true), ("TailTransition", false)] {
                if let Some((label, fade, two_sided)) = self.transition(row, key, duration, name) {
                    if matches!(
                        label,
                        "Constant Power" | "Constant Gain" | "Exponential Fade"
                    ) {
                        let easing = if label == "Constant Gain" {
                            Easing::Linear
                        } else {
                            Easing::EaseInOut
                        };
                        if incoming {
                            gain.fade_in = Some(fade);
                            gain.fade_in_easing = easing;
                        } else {
                            gain.fade_out = Some(fade);
                            gain.fade_out_easing = easing;
                        }
                        if two_sided || label != "Constant Gain" {
                            self.issue(
                                name,
                                format!("{label} uses Plastic's clip-envelope approximation"),
                                false,
                            );
                        }
                    } else {
                        self.issue(name, format!("unsupported audio transition {label}"), false);
                    }
                }
            }
            let media = self.add_media(
                path,
                "audio",
                MediaKind::Audio {
                    duration: media_duration,
                },
            );
            Content::Audio {
                media,
                src_in,
                gain,
                speed,
            }
        } else {
            let (width, height) =
                picture.context("video media has invalid or missing Premiere frame dimensions")?;
            let key_clock = (speed.rate == 1.0 && !retimed).then_some(src_in);
            let (mut look, keys) = self.look(&components, name, width, height, entity, key_clock)?;
            imported_keys = keys;
            for (key, incoming) in [("HeadTransition", true), ("TailTransition", false)] {
                if let Some((label, fade, two_sided)) = self.transition(row, key, duration, name) {
                    if matches!(
                        label,
                        "AE.ADBE Cross Dissolve New"
                            | "AE.AE_Impact_Dissolve"
                            | "AE.ADBE Dip To Black"
                            | "ADBE Cross Dissolve"
                    ) {
                        let preset = if label.contains("Dip To Black") {
                            "fade"
                        } else {
                            "dissolve"
                        };
                        let transition = Some(Transition {
                            preset: preset.into(),
                            duration: Some(fade),
                            direction: None,
                            easing: None,
                        });
                        if incoming {
                            look.transition_in = transition;
                        } else {
                            look.transition_out = transition;
                        }
                        if two_sided {
                            self.issue(
                                name,
                                format!(
                                    "{label} is attached to the clip edge rather than centered"
                                ),
                                false,
                            );
                        }
                    } else {
                        self.issue(name, format!("unsupported video transition {label}"), false);
                    }
                }
            }
            if still {
                let media = self.add_media(path, "image", MediaKind::Image { width, height });
                Content::Image { media, look }
            } else {
                let media_duration = video
                    .and_then(|n| positive(n, "Duration"))
                    .or_else(|| positive(source, "OriginalDuration"))
                    .unwrap_or(src_out)
                    .max(src_out);
                let media = self.add_media(
                    path,
                    "video",
                    MediaKind::Video {
                        width,
                        height,
                        duration: media_duration,
                        has_audio: audio.is_some(),
                    },
                );
                // Premiere's audio track items carry their own times even when linked to picture.
                Content::Video {
                    media,
                    src_in,
                    audio: None,
                    audio_source: None,
                    look,
                    speed,
                }
            }
        };
        components.report(self, name, &imported_keys);
        let id = format!("premiere-item-{}", self.next_item);
        self.next_item += 1;
        Ok(Item {
            id,
            name: name.into(),
            start,
            end,
            hidden,
            z_index: 0.0,
            content,
            unsupported: BTreeMap::new(),
        })
    }

    fn transition(
        &mut self,
        row: Xml<'a, 'input>,
        key: &str,
        clip_duration: Time,
        name: &str,
    ) -> Option<(&'a str, Time, bool)> {
        down(row, &[key])?;
        let parsed = (|| {
            let tr = down(self.graph.at(row, &[key])?, &["TransitionTrackItem"])?;
            let track = down(tr, &["TrackItem"])?;
            let from = timing(track, "Start").unwrap_or(Time::ZERO);
            let to = timing(track, "End")?;
            let duration = Time(to.0.checked_sub(from.0)?);
            (duration > Time::ZERO).then(|| {
                (
                    value(tr, "MatchName").unwrap_or("unknown transition"),
                    duration.min(clip_duration),
                    flag(tr, "HasIncomingClip") && flag(tr, "HasOutgoingClip"),
                )
            })
        })();
        if parsed.is_none() {
            self.issue(name, format!("invalid {key} transition"), false);
        }
        parsed
    }

    fn look(
        &mut self,
        components: &Components<'a, 'input>,
        name: &str,
        width: u32,
        height: u32,
        entity: Xml<'a, 'input>,
        key_clock: Option<Time>,
    ) -> Result<(Look, Vec<roxmltree::NodeId>)> {
        let number = |names: &[&str], label, id, default| {
            components
                .param(names, label, Some(id))
                .and_then(|p| {
                    param_value(p)?
                        .parse::<f32>()
                        .ok()
                        .filter(|x| x.is_finite())
                })
                .unwrap_or(default)
        };
        const MOTION: &[&str] = &["AE.ADBE Motion"];
        const CROP: &[&str] = &["AE.ADBE AECrop"];
        const OPACITY: &[&str] = &["AE.ADBE Opacity"];
        let mut look = Look {
            crop: Crop {
                left: number(CROP, "Left", 1, 0.0) + number(MOTION, "Crop Left", 8, 0.0),
                top: number(CROP, "Top", 2, 0.0) + number(MOTION, "Crop Top", 9, 0.0),
                right: number(CROP, "Right", 3, 0.0) + number(MOTION, "Crop Right", 10, 0.0),
                bottom: number(CROP, "Bottom", 4, 0.0) + number(MOTION, "Crop Bottom", 11, 0.0),
            },
            opacity: opacity(number(OPACITY, "Opacity", 1, 100.0)),
            ..Look::default()
        };
        if [
            look.crop.left,
            look.crop.right,
            look.crop.top,
            look.crop.bottom,
        ]
        .iter()
        .any(|v| !(0.0..=100.0).contains(v))
            || look.crop.left + look.crop.right >= 100.0
            || look.crop.top + look.crop.bottom >= 100.0
        {
            self.issue(name, "invalid crop was not imported", false);
            look.crop = Crop::default();
        }
        let canvas = self.result.project.canvas;
        let position = |s: &str| {
            let (x, y) = s.split_once(':')?;
            let x = (finite_number(x)? - 0.5) * canvas.width as f32 * 1080.0 / canvas.height as f32;
            let y = (finite_number(y)? - 0.5) * 1080.0;
            (x.is_finite() && y.is_finite()).then_some([x, y])
        };
        let position_param = components.param(MOTION, "Position", Some(1));
        if let Some([x, y]) = position_param.and_then(param_value).and_then(position) {
            look.transform.x = x;
            look.transform.y = y;
        }
        let fit = (canvas.width as f32 / width as f32).min(canvas.height as f32 / height as f32);
        let scale_to_frame = flag(entity, "ScaleToFrameSize")
            || matches!(value(entity, "ScaleToFramePolicy"), Some("1" | "2"));
        let scale = |percent: f32| (percent / 100.0 / if scale_to_frame { 1.0 } else { fit }).max(0.0001);
        let scale_percent = number(MOTION, "Scale", 2, 100.0);
        look.transform.scale = scale(scale_percent);
        look.transform.rotation = number(MOTION, "Rotation", 5, 0.0);
        let mut imported_keys = Vec::new();
        if let Some(param) = components.param(OPACITY, "Blend Mode", Some(2)) {
            let (first, animated) = {
                let mut keys = effect_parameter_keys(param, &mut self.component_budget);
                let first = keys.next().transpose()?.or_else(|| start_key_value(param));
                (first, keys.next().transpose()?.is_some())
            };
            if let Some(value) = first
                && let Ok(id) = value.parse::<f64>()
                && id.is_finite()
            {
                match premiere_blend(id) {
                    Some(mode) => look.blend = mode,
                    None => self.issue(name, format!("unsupported blend mode {value}"), false),
                }
            }
            if animated {
                self.issue(name, "animated blend mode uses its first value", false);
            }
            imported_keys.push(param.id());
        }
        if let (Some(clock), Some(param)) = (key_clock, position_param)
            && let Some(tracks) = effect_keyframes(param, clock, [KeyProp::X, KeyProp::Y], position, &mut self.component_budget)
        {
            look.keyframes.extend(tracks);
            imported_keys.push(param.id());
        }
        for (names, label, id, prop, convert) in [
            (MOTION, "Scale", 2, KeyProp::Scale, &scale as &dyn Fn(f32) -> f32),
            (MOTION, "Rotation", 5, KeyProp::Rotation, &std::convert::identity),
            (OPACITY, "Opacity", 1, KeyProp::Opacity, &opacity),
        ] {
            if let (Some(clock), Some(param)) = (key_clock, components.param(names, label, Some(id)))
                && let Some(tracks) = effect_keyframes(param, clock, [prop], |s| Some([convert(finite_number(s)?)]), &mut self.component_budget)
            {
                look.keyframes.extend(tracks);
                imported_keys.push(param.id());
            }
        }
        let adobe_blur = components.param(&[ADOBE_BLUR], "Blurriness", Some(1));
        let impact_blur = components.param(&[IMPACT_BLUR], "Amount", Some(3));
        if adobe_blur.is_some() && impact_blur.is_some() {
            self.issue(name, "stacked blur effects use only Adobe Gaussian Blur", false);
        }
        if let Some((param, units)) = adobe_blur
            .map(|p| (p, 1.0))
            .or(impact_blur.map(|p| (p, 5.7)))
        {
            if let Some(amount) = param_value(param)
                .and_then(|s| s.parse::<f32>().ok())
                .filter(|a| a.is_finite())
            {
                // the reference editor converts source-space blur to its compositor radius.
                let source_scale = scale_percent / 100.0 * if scale_to_frame { fit } else { 1.0 };
                look.blur = blur_radius(amount, units, source_scale);
                let radius = |s: &str| Some([blur_radius(finite_number(s)?, units, source_scale)]);
                if let Some(tracks) = key_clock.and_then(|clock| effect_keyframes(param, clock, [KeyProp::GaussianBlur], radius, &mut self.component_budget)) {
                    look.keyframes.extend(tracks);
                    imported_keys.push(param.id());
                }
            } else {
                self.issue(name, "invalid blur amount was not imported", false);
            }
        }
        if components
            .param(MOTION, "Anchor Point", Some(6))
            .and_then(param_value)
            .is_some_and(|p| p != "0.5:0.5")
        {
            self.issue(name, "non-default anchor point was not imported", false);
        }
        Ok((look, imported_keys))
    }

    fn add_media(&mut self, path: PathBuf, type_key: &'static str, kind: MediaKind) -> String {
        let key = (path.clone(), type_key);
        if let Some(id) = self.media_keys.get(&key) {
            return id.clone();
        }
        let id = format!("premiere-{type_key}-{}", self.media_keys.len() + 1);
        let name = path
            .file_name()
            .map_or_else(|| id.clone(), |name| name.to_string_lossy().into_owned());
        self.result
            .project
            .media
            .insert(id.clone(), Media { name, path, kind });
        self.media_keys.insert(key, id.clone());
        id
    }
}

struct Components<'a, 'input>(Vec<(&'a str, Vec<Xml<'a, 'input>>)>);

fn param_value<'a, 'input>(param: Xml<'a, 'input>) -> Option<&'a str> {
    let key_value = |raw: &'a str| raw.split(';').next()?.split(',').nth(1)
        .map(str::trim).filter(|s| !s.is_empty());
    value(param, "Keyframes").and_then(key_value)
        .or_else(|| value(param, "StartKeyframe").and_then(key_value))
        .or_else(|| value(param, "CurrentValue"))
}

fn start_key_value<'a, 'input>(param: Xml<'a, 'input>) -> Option<&'a str> {
    value(param, "StartKeyframe")?.split(',').nth(1).map(str::trim)
}

fn effect_parameter_keys<'a, 'input>(
    param: Xml<'a, 'input>,
    budget: &mut usize,
) -> impl Iterator<Item = Result<&'a str>> {
    value(param, "Keyframes")
        .into_iter()
        .flat_map(|raw| raw.split(';'))
        .filter_map(move |key| {
            if let Err(error) = component_step(budget) {
                return Some(Err(error));
            }
            let mut fields = key.split(',');
            fields.next()?.trim().parse::<i128>().ok()?;
            Some(Ok(fields.next().unwrap_or_default().trim()))
        })
}

fn blur_radius(amount: f32, units: f64, source_scale: f32) -> f32 {
    (f64::from(amount) * units * f64::from(source_scale) / 3.2).clamp(0.0, 50.0) as f32
}

fn finite_number(raw: &str) -> Option<f32> {
    raw.trim().parse::<f32>().ok().filter(|n| n.is_finite())
}

fn opacity(percent: f32) -> f32 {
    (percent / 100.0).clamp(0.0, 1.0)
}

fn premiere_blend(value: f64) -> Option<BlendMode> {
    Some(match value {
        18.0 => BlendMode::Normal,
        17.0 => BlendMode::Multiply,
        22.0 => BlendMode::Screen,
        19.0 => BlendMode::Overlay,
        3.0 => BlendMode::Darken,
        11.0 => BlendMode::Lighten,
        2.0 => BlendMode::ColorDodge,
        1.0 => BlendMode::ColorBurn,
        _ => return None,
    })
}

fn effect_keyframes<const N: usize>(
    param: Xml<'_, '_>, clock: Time, properties: [KeyProp; N],
    convert: impl Fn(&str) -> Option<[f32; N]>, budget: &mut usize,
) -> Option<[KeyframeTrack; N]> {
    let parse = |entry: &str| {
        component_step(budget).ok()?;
        let mut fields = entry.split(',').map(str::trim);
        let at = Time(time(fields.next()?)?.0.checked_sub(clock.0)?);
        let values = convert(fields.next()?)?;
        let mode = fields.next().map(str::parse::<u8>).transpose().ok()?.unwrap_or(0);
        values.iter().all(|value| value.is_finite()).then_some((at, values, mode))
    };
    let keys = value(param, "Keyframes")?.split(';').filter(|s| !s.trim().is_empty())
        .map(parse).collect::<Option<Vec<_>>>()?;
    if keys.is_empty() || keys.windows(2).any(|w| {
        let (early, late) = ((w[0].0).0, (w[1].0).0);
        late.checked_sub(early).is_none_or(|span| span <= 0)
    }) {
        return None;
    }
    let ease_in_out = keys.iter().any(|&(_, _, mode)| mode == 5);
    Some(std::array::from_fn(|axis| {
        let mut keyframes = Vec::with_capacity(keys.len());
        for (index, &(time, values, mode)) in keys.iter().enumerate() {
            let value = values[axis];
            keyframes.push(Keyframe { time, value, ease: None });
            // the reference editor models a hold by keeping the value until 1 ms before the next key.
            if mode == 4 && let Some((next, _, _)) = keys.get(index + 1)
                && let Some(hold) = next.0.checked_sub(Time::from_millis(1).0).map(Time)
                && hold > time
            {
                keyframes.push(Keyframe { time: hold, value, ease: None });
            }
        }
        KeyframeTrack { property: properties[axis], keyframes, ease_in_out, repeat: None }
    }))
}

impl<'a, 'input> Components<'a, 'input> {
    fn new(
        importer: &mut Importer<'_, 'a, 'input>,
        row: Xml<'a, 'input>,
        name: &str,
    ) -> Result<Self> {
        let mut result = Self(Vec::new());
        let Some(reference) = down(row, &["ComponentOwner", "Components"]) else {
            return Ok(result);
        };
        let Some(chain) = importer.graph.resolve(reference) else {
            importer.issue(name, "dangling effect chain reference", false);
            return Ok(result);
        };
        for reference in down(chain, &["ComponentChain", "Components"])
            .into_iter()
            .flat_map(elements)
        {
            component_step(&mut importer.component_budget)?;
            let Some(node) = importer.graph.resolve(reference) else {
                importer.issue(name, "dangling effect reference", false);
                continue;
            };
            let params =
                down(node, &["Component"]).or_else(|| down(node, &["AudioComponent", "Component"]));
            if params.is_some_and(|params| flag(params, "Bypass")) {
                continue;
            }
            let Some(kind) = value(node, "MatchName").or_else(|| value(node, "FilterMatchName"))
            else {
                importer.issue(
                    name,
                    format!("unsupported unnamed effect {}", tag(node)),
                    false,
                );
                continue;
            };
            let mut values = Vec::new();
            for reference in params
                .and_then(|params| down(params, &["Params"]))
                .into_iter()
                .flat_map(elements)
            {
                component_step(&mut importer.component_budget)?;
                if let Some(parameter) = importer.graph.resolve(reference) {
                    values.push(parameter);
                } else {
                    importer.issue(name, format!("dangling {kind} parameter reference"), false);
                }
            }
            result.0.push((kind, values));
        }
        Ok(result)
    }

    fn param(&self, names: &[&str], label: &str, id: Option<u32>) -> Option<Xml<'a, 'input>> {
        self.0
            .iter()
            .find(|(name, _)| names.contains(name))?
            .1
            .iter()
            .copied()
            .find(|&p| {
                value(p, "Name") == Some(label)
                    || id.is_some_and(|id| {
                        value(p, "ParameterID").and_then(|n| n.parse().ok()) == Some(id)
                    })
            })
    }

    fn changed_channel_volume(&self, budget: &mut usize) -> Result<bool> {
        let Some((_, params)) = ["Internal Channel Volume Stereo", "Internal Channel Volume Mono"]
            .into_iter()
            .find_map(|kind| self.0.iter().find(|(name, _)| *name == kind))
        else {
            return Ok(false);
        };
        let changed = |s: &str| !s.is_empty() && s.parse::<f64>().ok() != Some(UNITY_VOLUME);
        for &param in params {
            if value(param, "Name") == Some("Bypass") {
                continue;
            }
            if start_key_value(param).is_some_and(changed) {
                return Ok(true);
            }
            for key in effect_parameter_keys(param, budget) {
                if changed(key?) {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    fn report(&self, importer: &mut Importer<'_, 'a, 'input>, clip: &str, imported_keys: &[roxmltree::NodeId]) {
        for (kind, params) in &self.0 {
            let allowed: &[&str] = match *kind {
                "AE.ADBE Motion" => &[
                    "Position",
                    "Scale",
                    "Rotation",
                    "Anchor Point",
                    "Crop Left",
                    "Crop Top",
                    "Crop Right",
                    "Crop Bottom",
                ],
                "AE.ADBE Opacity" => &["Opacity"],
                "AE.ADBE AECrop" => &["Left", "Top", "Right", "Bottom"],
                ADOBE_BLUR => &["Blurriness"],
                IMPACT_BLUR => &["Amount"],
                "Internal Volume Stereo" | "Internal Volume Mono" => &["Level", "Mute"],
                "Internal Channel Volume Stereo" | "Internal Channel Volume Mono" => continue,
                _ => {
                    importer.issue(clip, format!("unsupported effect {kind}"), false);
                    continue;
                }
            };
            for &param in params {
                if imported_keys.contains(&param.id()) {
                    continue;
                }
                let name = value(param, "Name").unwrap_or("unnamed parameter");
                if value(param, "Keyframes").is_some() {
                    importer.issue(
                        clip,
                        format!("{kind}: animated {name} uses its first value"),
                        false,
                    );
                } else if !allowed.contains(&name)
                    && param_value(param).is_some()
                {
                    importer.issue(clip, format!("unsupported {kind} parameter {name}"), false);
                }
            }
        }
    }
}

fn component_step(remaining: &mut usize) -> Result<()> {
    *remaining = remaining
        .checked_sub(1)
        .context("Premiere effect reference limit exceeded")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{Compression, write::GzEncoder};
    use std::fs;
    use std::io::Write;

    const SEQUENCE: &str = r#"
<Sequence ObjectUID="primary"><Name>First &amp; main</Name><TrackGroups>
  <TrackGroup><First>0</First><Second ObjectRef="1"/></TrackGroup>
  <TrackGroup><First>1</First><Second ObjectRef="2"/></TrackGroup>
</TrackGroups></Sequence>
"#;
    const OBJECTS: &str = r#"
<VideoTrackGroup ObjectID="1"><FrameRect>0,0,1920,1080</FrameRect>
  <TrackGroup><FrameRate>8467200000</FrameRate><Tracks><Track ObjectURef="v1"/><Track ObjectURef="v2"/></Tracks></TrackGroup>
</VideoTrackGroup>
<AudioTrackGroup ObjectID="2"><TrackGroup><Tracks><Track ObjectURef="a1"/></Tracks></TrackGroup></AudioTrackGroup>
<VideoClipTrack ObjectUID="v1"><ClipTrack><Track><Index>0</Index><Name>Bottom</Name></Track>
  <ClipItems><TrackItems><TrackItem ObjectRef="56"/></TrackItems></ClipItems></ClipTrack></VideoClipTrack>
<VideoClipTrack ObjectUID="v2"><ClipTrack><Track><Index>1</Index><Name>Picture</Name></Track>
  <ClipItems><TrackItems><TrackItem ObjectRef="3"/><TrackItem ObjectRef="55"/></TrackItems></ClipItems></ClipTrack></VideoClipTrack>
<AudioClipTrack ObjectUID="a1"><ClipTrack><Track><Index>0</Index><Name>Dialogue</Name></Track>
  <ClipItems><TrackItems><TrackItem ObjectRef="4"/></TrackItems></ClipItems></ClipTrack></AudioClipTrack>
<VideoClipTrackItem ObjectID="3"><ClipTrackItem><TrackItem><Start>254016000000</Start><End>1016064000000</End></TrackItem>
  <SubClip ObjectRef="5"/><ComponentOwner><Components ObjectRef="10"/></ComponentOwner><HeadTransition ObjectRef="16"/>
</ClipTrackItem></VideoClipTrackItem>
<AudioClipTrackItem ObjectID="4"><ClipTrackItem><TrackItem><Start>127008000000</Start><End>1143072000000</End></TrackItem>
  <SubClip ObjectRef="6"/><HeadTransition ObjectRef="17"/><TailTransition ObjectRef="18"/>
</ClipTrackItem></AudioClipTrackItem>
<SubClip ObjectID="5"><Name>Picture shot</Name><Clip ObjectRef="7"/></SubClip>
<SubClip ObjectID="6"><Name>Audio shot</Name><Clip ObjectRef="8"/></SubClip>
<VideoClip ObjectID="7"><Clip><Source ObjectRef="21"/><InPoint>508032000000</InPoint><OutPoint>1270080000000</OutPoint></Clip></VideoClip>
<AudioClip ObjectID="8"><Gain>0.8</Gain><Clip><Source ObjectRef="22"/><InPoint>381024000000</InPoint><OutPoint>1397088000000</OutPoint></Clip></AudioClip>
<VideoComponentChain ObjectID="10"><ComponentChain><Components>
  <Component ObjectRef="11"/><Component ObjectRef="12"/></Components></ComponentChain></VideoComponentChain>
<VideoFilterComponent ObjectID="11"><MatchName>AE.ADBE AECrop</MatchName><Component><Params><Param ObjectRef="19"/><Param ObjectRef="20"/></Params></Component></VideoFilterComponent>
<VideoFilterComponent ObjectID="12"><MatchName>AE.ADBE Unported</MatchName><Component/></VideoFilterComponent>
<VideoTransitionTrackItem ObjectID="16"><TransitionTrackItem><TrackItem><Start>254016000000</Start><End>317520000000</End></TrackItem><MatchName>AE.ADBE Cross Dissolve New</MatchName></TransitionTrackItem></VideoTransitionTrackItem>
<AudioTransitionTrackItem ObjectID="17"><TransitionTrackItem><TrackItem><Start>127008000000</Start><End>190512000000</End></TrackItem><MatchName>Constant Gain</MatchName></TransitionTrackItem></AudioTransitionTrackItem>
<AudioTransitionTrackItem ObjectID="18"><TransitionTrackItem><TrackItem><Start>1016064000000</Start><End>1143072000000</End></TrackItem><MatchName>Constant Power</MatchName></TransitionTrackItem></AudioTransitionTrackItem>
<VideoComponentParam ObjectID="19"><Name>Left</Name><ParameterID>1</ParameterID><StartKeyframe>0,12.5</StartKeyframe></VideoComponentParam>
<VideoComponentParam ObjectID="20"><Name>Top</Name><ParameterID>2</ParameterID><Keyframes>0,5,0;254016000000,10,0</Keyframes></VideoComponentParam>
<VideoMediaSource ObjectID="21"><MediaSource><Media ObjectURef="shared"/></MediaSource></VideoMediaSource>
<AudioMediaSource ObjectID="22"><MediaSource><Media ObjectURef="shared"/></MediaSource></AudioMediaSource>
<Media ObjectUID="shared"><ActualMediaFilePath>/missing/original.mov</ActualMediaFilePath><RelativePath>media\linked.mov</RelativePath>
  <VideoStream ObjectRef="24"/><AudioStream ObjectRef="25"/></Media>
<VideoStream ObjectID="24"><FrameRect>0,0,1920,1080</FrameRect><Duration>2540160000000</Duration></VideoStream>
<AudioStream ObjectID="25"><Duration>2540160000000</Duration></AudioStream>
<Title ObjectID="55"/>
<VideoClipTrackItem ObjectID="56"><ClipTrackItem><TrackItem><End>254016000000</End></TrackItem><SubClip ObjectRef="57"/></ClipTrackItem></VideoClipTrackItem>
<SubClip ObjectID="57"><Name>Nested cut</Name><Clip ObjectRef="58"/></SubClip>
<VideoClip ObjectID="58"><Clip><Source ObjectRef="59"/></Clip></VideoClip>
<VideoSequenceSource ObjectID="59"><SequenceSource><Sequence ObjectURef="nested"/></SequenceSource></VideoSequenceSource>
<Sequence ObjectUID="nested"><Name>Nested sequence</Name><TrackGroups><TrackGroup><Second ObjectRef="99"/></TrackGroup></TrackGroups></Sequence>
<VideoTrackGroup ObjectID="99"><FrameRect>0,0,1920,1080</FrameRect><TrackGroup><FrameRate>8467200000</FrameRate></TrackGroup></VideoTrackGroup>
"#;

    fn xml(extra_sequence: bool) -> String {
        let second = if extra_sequence {
            SEQUENCE
                .replace("primary", "second")
                .replace("First &amp; main", "Alternate cut")
        } else {
            String::new()
        };
        format!("<?xml version=\"1.0\"?><PremiereData>{SEQUENCE}{second}{OBJECTS}</PremiereData>")
    }

    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "plastic-premiere-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            fs::create_dir_all(path.join("media")).unwrap();
            // Core uses the stream metadata saved by Premiere. The file is only referenced.
            fs::write(path.join("media/linked.mov"), b"fixture media path").unwrap();
            Self(path)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn gzip_native_graph_keeps_trims_split_audio_fades_and_crop() {
        let root = Fixture::new();
        let file = root.0.join("fixture.prproj");
        let mut gzip = GzEncoder::new(File::create(&file).unwrap(), Compression::fast());
        gzip.write_all(xml(false).as_bytes()).unwrap();
        gzip.finish().unwrap();
        let imported = read(&file, None).unwrap();
        assert_eq!(imported.project.name, "First & main");
        assert_eq!(imported.project.canvas.fps, 30);
        assert_eq!(
            imported
                .project
                .tracks
                .iter()
                .map(|t| t.name.as_str())
                .collect::<Vec<_>>(),
            ["Picture", "Bottom", "Dialogue"]
        );
        let picture = &imported.project.tracks[0].items[0];
        let audio = &imported.project.tracks[2].items[0];
        assert_eq!(
            (
                picture.start.secs(),
                picture.end.secs(),
                audio.start.secs(),
                audio.end.secs()
            ),
            (1.0, 4.0, 0.5, 4.5)
        );
        let Content::Video {
            src_in,
            audio: None,
            look,
            media: v,
            speed,
            ..
        } = &picture.content
        else {
            panic!("{picture:?}")
        };
        assert_eq!(
            (src_in.secs(), speed.source_end.unwrap().secs()),
            (2.0, 5.0)
        );
        assert_eq!((look.crop.left, look.crop.top), (12.5, 5.0));
        assert_eq!(
            look.transition_in
                .as_ref()
                .unwrap()
                .duration
                .unwrap()
                .secs(),
            0.25
        );
        let Content::Audio {
            src_in,
            gain,
            media: a,
            speed,
        } = &audio.content
        else {
            panic!("{audio:?}")
        };
        assert_eq!(
            (src_in.secs(), speed.source_end.unwrap().secs(), gain.volume),
            (1.5, 5.5, 80)
        );
        assert_eq!(
            (
                gain.fade_in.unwrap().secs(),
                gain.fade_out.unwrap().secs(),
                gain.fade_in_easing
            ),
            (0.25, 0.5, Easing::Linear)
        );
        assert_ne!(v, a);
        assert_eq!(
            imported.project.media[v].path,
            imported.project.media[a].path
        );
        assert_eq!(
            imported.project.media[v].path,
            root.0.join("media/linked.mov").canonicalize().unwrap()
        );
        assert!(
            imported
                .issues
                .iter()
                .any(|issue| issue.skipped && issue.detail.contains("nested sequences"))
        );
        assert!(
            imported
                .issues
                .iter()
                .any(|issue| issue.skipped && issue.detail.contains("Title"))
        );
        assert!(
            imported
                .issues
                .iter()
                .any(|issue| !issue.skipped && issue.detail.contains("AE.ADBE Unported"))
        );
        let bundle = root.0.join("new.plastic");
        imported.project.save_new(&bundle).unwrap();
        assert_eq!(Project::load(&bundle).unwrap(), imported.project);
        assert!(imported.project.save_new(&bundle).is_err());
    }

    #[test]
    fn multi_sequence_requires_explicit_name_or_id_and_reports_missing_media() {
        let root = Fixture::new();
        let xml = xml(true);
        let error = parse(&xml, &root.0, None).err().unwrap().to_string();
        assert!(
            error.contains("First & main")
                && error.contains("Alternate cut")
                && !error.contains("Nested sequence")
        );
        assert_eq!(
            parse(&xml, &root.0, Some("alternate cut"))
                .unwrap()
                .sequence_id,
            "second"
        );
        let missing = root.0.join("not-relocated");
        let imported = parse(&xml, &missing, Some("primary")).unwrap();
        assert_eq!(imported.project.item_count(), 0);
        assert!(
            imported
                .issues
                .iter()
                .any(|i| i.skipped && i.detail.contains("missing media"))
        );
    }

    #[test]
    fn reports_unattached_transitions_and_ignores_duplicate_item_refs() {
        let root = Fixture::new();
        let xml = xml(false)
            .replace("<TrackItem ObjectRef=\"55\"/>", "<TrackItem ObjectRef=\"3\"/><TrackItem ObjectRef=\"55\"/>")
            .replace(
                "<TrackItem ObjectRef=\"4\"/></TrackItems></ClipItems>",
                "<TrackItem ObjectRef=\"4\"/></TrackItems></ClipItems><TransitionItems><TrackItems><TrackItem ObjectRef=\"17\"/><TrackItem ObjectRef=\"99\"/></TrackItems></TransitionItems>",
            );
        let imported = parse(&xml, &root.0, None).unwrap();
        assert_eq!(imported.project.item_count(), 2);
        assert!(
            imported
                .issues
                .iter()
                .any(|i| i.skipped && i.detail.contains("duplicate clip reference"))
        );
        assert!(imported.issues.iter().any(|i| i.skipped
            && i.detail.contains("unattached transition")
            && i.detail.contains("99")));
        assert!(
            !imported
                .issues
                .iter()
                .any(|i| i.detail.contains("unattached transition") && i.detail.contains("17"))
        );
    }

    #[test]
    fn unsupported_track_groups_are_reported_without_disturbing_video() {
        let root = Fixture::new();
        let xml = xml(false)
            .replacen(
                "</TrackGroups>",
                "<TrackGroup><Second ObjectRef=\"102\"/></TrackGroup></TrackGroups>",
                1,
            )
            .replace(
                "</PremiereData>",
                "<CaptionTrackGroup ObjectID=\"102\"/></PremiereData>",
            );
        let imported = parse(&xml, &root.0, None).unwrap();
        assert_eq!(imported.project.item_count(), 2);
        assert!(
            imported
                .issues
                .iter()
                .any(|issue| issue.skipped && issue.detail.contains("CaptionTrackGroup"))
        );
    }

    #[test]
    fn dangling_effect_references_are_visible_without_losing_the_clip() {
        let root = Fixture::new();
        let xml = xml(false).replace(
            "<Component ObjectRef=\"12\"/>",
            "<Component ObjectRef=\"102\"/>",
        );
        let imported = parse(&xml, &root.0, None).unwrap();
        assert_eq!(imported.project.item_count(), 2);
        assert!(imported.issues.iter().any(|issue| !issue.skipped
            && issue.item == "Picture shot"
            && issue.detail == "dangling effect reference"));
    }

    #[test]
    fn rejects_canvas_dimensions_outside_the_render_limit() {
        let root = Fixture::new();
        let xml = xml(false).replacen("0,0,1920,1080", "0,0,20000,1080", 1);
        let error = parse(&xml, &root.0, None).err().unwrap();
        assert!(
            error
                .to_string()
                .contains("invalid or missing Premiere sequence dimensions")
        );
    }

    #[test]
    fn malformed_trim_is_reported_instead_of_starting_at_zero() {
        let root = Fixture::new();
        let xml = xml(false).replace(
            "<InPoint>508032000000</InPoint>",
            "<InPoint>unknown</InPoint>",
        );
        let imported = parse(&xml, &root.0, None).unwrap();
        assert_eq!(imported.project.item_count(), 1);
        assert!(
            imported
                .issues
                .iter()
                .any(|i| i.skipped && i.item == "Picture shot" && i.detail.contains("InPoint"))
        );
    }

    #[test]
    fn gzip_xml_limit_applies_after_decompression() {
        let root = Fixture::new();
        let file = root.0.join("limit.prproj");
        let mut gzip = GzEncoder::new(File::create(&file).unwrap(), Compression::fast());
        gzip.write_all(" ".repeat(2048).as_bytes()).unwrap();
        gzip.finish().unwrap();
        assert!(file.metadata().unwrap().len() < 1024);
        assert_eq!(read_xml(&file, 2048).unwrap().len(), 2048);
        assert!(
            read_xml(&file, 1024)
                .unwrap_err()
                .to_string()
                .contains("exceeds")
        );
    }

    #[test]
    fn rejects_duplicate_refs_unknown_document_types_and_dtds() {
        for xml in [
            "<PremiereData><Record ObjectID='1'/><Record ObjectID='1'/></PremiereData>",
            "<xmeml/>",
            "<!DOCTYPE data [<!ENTITY label 'fixture'>]><PremiereData>&label;</PremiereData>",
        ] {
            assert!(parse(xml, Path::new("."), None).is_err());
        }
    }
}

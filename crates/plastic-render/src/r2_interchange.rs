use super::{TemporaryPath, require_no_placeholders, unique_sibling};
use anyhow::{Context, Result, ensure};
use plastic_core::model::{Content, MediaKind, Project, Speed};
use plastic_core::time::{FLICKS_PER_SEC, Time};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[path = "r2_edl.rs"]
mod edl;
#[path = "r2_otio.rs"]
mod otio;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimelineFormat {
    Fcpxml,
    Premiere,
    Edl,
    Otio,
}

#[derive(serde::Serialize)]
pub struct TimelineExport {
    pub out: PathBuf,
    pub clips: usize,
    pub media_directory: Option<PathBuf>,
    pub warnings: Vec<String>,
}

struct Edit {
    fps: u32,
    duration: i64,
    picture: Vec<Vec<Cut>>,
    sound: Vec<Vec<Cut>>,
    assets: BTreeMap<String, Asset>,
    warnings: BTreeSet<String>,
}

struct Cut {
    media: String,
    name: String,
    start: i64,
    end: i64,
    source_in: Time,
    speed: Speed,
    gain: Option<f32>,
}

/// A ramp that never advances, such as a fragment cut from inside a freeze: one frame, no sound.
fn held(speed: &Speed) -> bool {
    speed.ramp.is_some() && speed.rate == 0.0
}

impl Cut {
    fn playback_rate(&self) -> f32 {
        let rate = self.speed.rate;
        if rate.is_finite() && rate > 0.0 { rate } else { 1.0 }
    }
}

struct Asset {
    path: PathBuf,
    number: usize,
    name: String,
    duration: Time,
    size: Option<(u32, u32)>,
    has_audio: bool,
    still: bool,
    clock: SourceClock,
}

impl Asset {
    fn fcpxml_time(&self, trim: Time) -> Time {
        let per = self.clock.frame_duration.0;
        let aligned = if self.size.is_some() && !self.still {
            Time((trim.0 as f64 / per as f64).round() as i64 * per)
        } else {
            trim
        };
        self.clock.timecode_start + aligned
    }
}

struct SourceClock {
    frame_duration: Time,
    timecode_start: Time,
    audio_channels: u64,
    sample_rate: u64,
}

impl SourceClock {
    fn read(path: &Path, fps: u32, sample_rate: u32, still: bool) -> Self {
        let mut clock = Self {
            frame_duration: Time::of_frame(1, fps),
            timecode_start: Time::ZERO,
            audio_channels: 2,
            sample_rate: u64::from(sample_rate),
        };
        if still || !path.is_file() {
            return clock;
        }
        let Ok(output) = Command::new("ffprobe")
            .args(["-v", "error", "-of", "json", "-show_entries",
                "stream=codec_type,channels,sample_rate,avg_frame_rate,r_frame_rate:stream_tags=timecode:format_tags=timecode"])
            .arg(path).stdin(Stdio::null()).output() else { return clock };
        if !output.status.success() {
            return clock;
        }
        let Ok(info) = serde_json::from_slice::<Value>(&output.stdout) else {
            return clock;
        };
        let Some(streams) = info["streams"].as_array() else {
            return clock;
        };
        if let Some(audio) = streams.iter().find(|s| s["codec_type"] == "audio") {
            clock.audio_channels = audio["channels"].as_u64().unwrap_or(clock.audio_channels);
            clock.sample_rate = audio["sample_rate"]
                .as_str()
                .and_then(|s| s.parse().ok())
                .unwrap_or(clock.sample_rate);
        }
        if let Some(video) = streams.iter().find(|s| s["codec_type"] == "video") {
            let rate = ["avg_frame_rate", "r_frame_rate"]
                .into_iter()
                .find_map(|key| {
                    let (num, den) = video[key].as_str()?.split_once('/')?;
                    let (num, den) = (num.parse::<u32>().ok()?, den.parse::<u32>().ok()?);
                    (num != 0
                        && den != 0
                        && (1.0..=240.0).contains(&(f64::from(num) / f64::from(den))))
                    .then_some((num, den))
                });
            if let Some((num, den)) = rate {
                clock.frame_duration = Time::of_pts(1, den, num);
                let tag = video["tags"]["timecode"]
                    .as_str()
                    .or_else(|| streams.iter().find_map(|s| s["tags"]["timecode"].as_str()))
                    .or_else(|| info["format"]["tags"]["timecode"].as_str());
                if let Some(frames) = tag.and_then(|tag| timecode_frames(tag, num, den)) {
                    clock.timecode_start = Time::of_pts(frames, den, num);
                }
            }
        }
        clock
    }
}

fn timecode_frames(tag: &str, num: u32, den: u32) -> Option<i64> {
    let nominal = (f64::from(num) / f64::from(den)).round() as i64;
    let fields: Vec<i64> = tag
        .split([':', ';'])
        .map(str::parse)
        .collect::<Result<_, _>>()
        .ok()?;
    let [hours, minutes, sec, frame] = fields[..] else {
        return None;
    };
    if !(0..24).contains(&hours)
        || !(0..60).contains(&minutes)
        || !(0..60).contains(&sec)
        || !(0..nominal).contains(&frame)
    {
        return None;
    }
    let minutes = hours * 60 + minutes;
    let drop = if tag.contains(';') {
        (nominal / 15) * (minutes - minutes / 10)
    } else {
        0
    };
    Some((minutes * 60 + sec) * nominal + frame - drop)
}

fn frame_time(n: i64, fps: u32) -> Time {
    Time(n * (FLICKS_PER_SEC / i64::from(fps)))
}

fn fcp_time(time: Time) -> String {
    let (mut n, mut d) = (time.0.unsigned_abs(), FLICKS_PER_SEC as u64);
    while d != 0 {
        (n, d) = (d, n % d);
    }
    let divisor = n as i64;
    format!("{}/{}s", time.0 / divisor, FLICKS_PER_SEC / divisor)
}

fn frame(time: Time, fps: u32) -> i64 {
    (time.secs() * f64::from(fps)).round() as i64
}

fn put(lanes: &mut Vec<Vec<Cut>>, cut: Cut) {
    if let Some(lane) = lanes
        .iter_mut()
        .find(|lane| lane.last().is_none_or(|last| last.end <= cut.start))
    {
        lane.push(cut);
    } else {
        lanes.push(vec![cut]);
    }
}

impl Edit {
    fn from_project(project: &Project, dir: &Path, fps: u32) -> Result<Self> {
        require_no_placeholders(project)?;
        ensure!(
            fps > 0 && fps <= 120 && FLICKS_PER_SEC % i64::from(fps) == 0,
            "timeline export needs a frame rate from 1 to 120 that divides flicks per second"
        );
        ensure!(
            project.canvas.width > 0 && project.canvas.height > 0,
            "timeline canvas is empty"
        );
        let mut edit = Self {
            fps,
            duration: frame(project.duration(), fps),
            picture: Vec::new(),
            sound: Vec::new(),
            assets: BTreeMap::new(),
            warnings: BTreeSet::new(),
        };
        let solo = project.tracks.iter().any(|track| track.solo);
        // Plastic stores the highest visual track first. Both XML formats number lanes bottom-up.
        for track in project.tracks.iter().rev().filter(|track| track.visible) {
            let audible = !track.muted && (!solo || track.solo);
            let mut picture = Vec::new();
            let mut sound = Vec::new();
            let mut items: Vec<_> = track.items.iter().filter(|item| !item.hidden).collect();
            items.sort_by_key(|item| item.start);
            for item in items {
                let (start, end) = (frame(item.start, fps), frame(item.end, fps));
                if start >= end {
                    edit.warnings
                        .insert(format!("{}: shorter than one output frame", item.id));
                    continue;
                }
                let cut = |media: &str, source_in, speed, gain| Cut {
                    media: media.to_owned(),
                    name: item.name.clone(),
                    start,
                    end,
                    source_in,
                    speed,
                    gain,
                };
                match &item.content {
                    Content::Video {
                        media,
                        src_in,
                        speed,
                        look,
                        ..
                    } => {
                        if held(speed) {
                            put(&mut picture, cut(media, *src_in, Speed::default(), None));
                            edit.warnings.insert(format!("{}: freeze frame exported as normal-speed video from its held frame", item.id));
                        } else {
                            put(&mut picture, cut(media, *src_in, *speed, None));
                            if speed.ramp.is_some() {
                                edit.warnings.insert(format!("{}: speed ramp exported at mean rate", item.id));
                            }
                        }
                        if *look != Default::default() || item.z_index != 0.0 {
                            edit.warnings.insert(format!(
                                "{}: exported the cut without its visual effects",
                                item.id
                            ));
                        }
                    }
                    Content::Image { media, look } => {
                        put(&mut picture, cut(media, Time::ZERO, Speed::default(), None));
                        if *look != Default::default() || item.z_index != 0.0 {
                            edit.warnings.insert(format!(
                                "{}: exported the cut without its visual effects",
                                item.id
                            ));
                        }
                    }
                    Content::Audio { .. } => {}
                    _ => {
                        edit.warnings.insert(format!(
                            "{}: this item type has no interchange representation",
                            item.id
                        ));
                    }
                }
                if audible
                    && let Some((media, src_in, gain, speed)) = item.content.sound()
                    && !speed.reverse
                    && !held(&speed)
                    && !gain.is_silent()
                    && matches!(
                        project.media.get(media).map(|m| &m.kind),
                        Some(
                            MediaKind::Audio { .. }
                                | MediaKind::Video {
                                    has_audio: true,
                                    ..
                                }
                        )
                    )
                {
                    put(
                        &mut sound,
                        cut(media, src_in, speed, Some(f32::from(gain.volume) / 100.0)),
                    );
                    if gain.fade_in.is_some() || gain.fade_out.is_some() {
                        edit.warnings
                            .insert(format!("{}: audio fades were not exported", item.id));
                    }
                    if gain.fx != plastic_core::fx::AudioFx::NONE {
                        edit.warnings.insert(format!("{}: audio effects were not exported", item.id));
                    }
                    if speed.ramp.is_some() {
                        edit.warnings.insert(format!("{}: audio speed ramp exported at mean rate", item.id));
                    }
                }
            }
            edit.picture.extend(picture);
            edit.sound.extend(sound);
        }
        let ids: BTreeSet<_> = edit
            .picture
            .iter()
            .chain(&edit.sound)
            .flatten()
            .map(|cut| &cut.media)
            .collect();
        ensure!(
            !ids.is_empty(),
            "timeline has no visible media cuts to export"
        );
        for (i, id) in ids.into_iter().enumerate() {
            let media = project
                .media
                .get(id)
                .with_context(|| format!("unknown media {id}"))?;
            let (size, duration, has_audio, still) = match media.kind {
                MediaKind::Video {
                    width,
                    height,
                    duration,
                    has_audio,
                } => (Some((width, height)), duration, has_audio, false),
                MediaKind::Audio { duration } => (None, duration, true, false),
                MediaKind::Image { width, height } => {
                    (Some((width, height)), Time::ZERO, false, true)
                }
                MediaKind::Code { .. } => {
                    anyhow::bail!("code media {id} cannot be relinked as a source clip")
                }
            };
            let path = project
                .media_path(dir, id)
                .expect("media exists in project");
            let path = std::path::absolute(path)?;
            let clock = SourceClock::read(&path, fps, project.canvas.sample_rate, still);
            edit.assets.insert(
                id.clone(),
                Asset {
                    path,
                    number: i + 1,
                    name: media.name.clone(),
                    duration,
                    size,
                    has_audio,
                    still,
                    clock,
                },
            );
        }
        Ok(edit)
    }
}

fn xml(s: &str) -> String {
    let mut out = String::new();
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\t'
            | '\n'
            | '\r'
            | '\u{20}'..='\u{d7ff}'
            | '\u{e000}'..='\u{fffd}'
            | '\u{10000}'..='\u{10ffff}' => out.push(ch),
            _ => out.push('\u{fffd}'),
        }
    }
    out
}

fn file_url(path: &Path) -> String {
    let mut url = String::from("file://localhost");
    for &byte in path.as_os_str().as_encoded_bytes() {
        if byte.is_ascii_alphanumeric() || b"/-._~".contains(&byte) {
            url.push(char::from(byte));
        } else {
            write!(url, "%{byte:02X}").unwrap();
        }
    }
    url
}

fn gain_db(gain: f32) -> f32 {
    20.0 * gain.max(0.000_001).log10()
}

struct FcpAnchor<'a> {
    range: std::ops::Range<i64>,
    primary: Option<&'a Cut>,
    connected: Vec<(i64, &'a Cut)>,
    markers: Vec<(i64, &'a str)>,
}

impl<'a> FcpAnchor<'a> {
    fn new(range: std::ops::Range<i64>, primary: Option<&'a Cut>) -> Self {
        Self {
            range,
            primary,
            connected: Vec::new(),
            markers: Vec::new(),
        }
    }

    fn at(anchors: &mut [Self], frame: i64) -> &mut Self {
        let index = anchors
            .partition_point(|a| a.range.end <= frame)
            .min(anchors.len() - 1);
        &mut anchors[index]
    }
}

fn fcp_cut(s: &mut String, edit: &Edit, cut: &Cut, lane: i64, offset: Time) -> &'static str {
    let fps = edit.fps;
    let t = |n| format!("{n}/{fps}s");
    let n = cut.end - cut.start;
    let asset = &edit.assets[&cut.media];
    let start = asset.fcpxml_time(cut.source_in);
    let id = asset.number;
    let sound = lane < 0;
    let element = if sound && asset.size.is_some() {
        "audio"
    } else {
        "asset-clip"
    };
    let enable = if sound { "" } else { " srcEnable=\"video\"" };
    let lane = if lane == 0 {
        String::new()
    } else {
        format!(" lane=\"{lane}\"")
    };
    writeln!(s, "<{element} name=\"{}\" ref=\"r{id}\"{lane} offset=\"{}\" start=\"{}\" duration=\"{}\"{enable}>",
        xml(&cut.name), fcp_time(offset), fcp_time(start), t(n)).unwrap();
    let duration = frame_time(n, fps);
    let rate = f64::from(cut.playback_rate());
    let travel = Time((duration.0 as f64 * rate).round() as i64);
    // The audio mixer advances at the playback rate without a source-end hold.
    let trim_end = if sound { None } else { cut.speed.source_end };
    let span = trim_end
        .map_or(travel, |end| (asset.fcpxml_time(end) - start).max(Time::ZERO));
    if rate != 1.0 || cut.speed.reverse || span < travel {
        // As in the renderer's source clock, an explicit end is a trim bound,
        // not a request to fit the whole source span into the clip duration.
        let delta = span.min(travel);
        let (a, b) = if cut.speed.reverse {
            (start + span, start + (span - delta))
        } else {
            (start, start + delta)
        };
        s.push_str("<timeMap>");
        let mut point = |at, value| {
            write!(s, "<timept time=\"{}\" value=\"{}\" interp=\"linear\"/>",
                fcp_time(start + at), fcp_time(value)).unwrap();
        };
        point(Time::ZERO, a);
        if span < travel {
            let hold = Time((span.0 as f64 / rate).round() as i64);
            if hold > Time::ZERO && hold < duration {
                point(hold, b);
            }
        }
        point(duration, b);
        s.push_str("</timeMap>\n");
    }
    if let Some(gain) = cut.gain.filter(|&gain| gain != 1.0) {
        writeln!(s, "<adjust-volume amount=\"{:.3}dB\"/>", gain_db(gain)).unwrap();
    }
    element
}

fn fcpxml(edit: &Edit, project: &Project) -> String {
    let fps = edit.fps;
    let t = |n| format!("{n}/{fps}s");
    let name = xml(&project.name);
    let (w, h) = (project.canvas.width, project.canvas.height);
    let mut s = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE fcpxml>\n<fcpxml version=\"1.10\">\n<resources>\n<format id=\"r0\" width=\"{w}\" height=\"{h}\" frameDuration=\"1/{fps}s\"/>\n"
    );
    for asset in edit.assets.values() {
        let id = asset.number;
        let format = if let Some((w, h)) = asset.size {
            writeln!(
                s,
                "<format id=\"f{id}\" width=\"{w}\" height=\"{h}\" frameDuration=\"{}\"/>",
                fcp_time(asset.clock.frame_duration),
            )
            .unwrap();
            format!(" hasVideo=\"1\" format=\"f{id}\"")
        } else {
            String::new()
        };
        let audio = if asset.has_audio {
            format!(
                " hasAudio=\"1\" audioSources=\"1\" audioChannels=\"{}\" audioRate=\"{}\"",
                asset.clock.audio_channels, asset.clock.sample_rate
            )
        } else {
            String::new()
        };
        let duration = if asset.still {
            String::new()
        } else {
            format!(" duration=\"{}\"", fcp_time(asset.duration))
        };
        writeln!(s, "<asset id=\"r{id}\" name=\"{}\" start=\"{}\"{duration}{format}{audio}><media-rep kind=\"original-media\" src=\"{}\"/></asset>",
            xml(&asset.name), fcp_time(asset.clock.timecode_start), file_url(&asset.path)).unwrap();
    }
    writeln!(s, "</resources>\n<library><event name=\"{name}\"><project name=\"{name}\"><sequence format=\"r0\" duration=\"{}\" tcStart=\"0s\" tcFormat=\"NDF\">\n<spine>",
        t(edit.duration)).unwrap();
    // The lowest picture lane is the primary storyline. Gaps preserve its
    // empty spans, and each connected clip uses its anchor's local clock.
    let mut anchors = Vec::new();
    let mut cursor = 0;
    for cut in edit.picture.first().into_iter().flatten() {
        if cursor < cut.start {
            anchors.push(FcpAnchor::new(cursor..cut.start, None));
        }
        anchors.push(FcpAnchor::new(cut.start..cut.end, Some(cut)));
        cursor = cut.end;
    }
    if cursor < edit.duration {
        anchors.push(FcpAnchor::new(cursor..edit.duration, None));
    }
    for (index, cuts) in edit.picture.iter().enumerate().skip(1) {
        for cut in cuts {
            FcpAnchor::at(&mut anchors, cut.start)
                .connected
                .push((index as i64, cut));
        }
    }
    for (index, cuts) in edit.sound.iter().enumerate() {
        for cut in cuts {
            FcpAnchor::at(&mut anchors, cut.start)
                .connected
                .push((-(index as i64 + 1), cut));
        }
    }
    for marker in &project.markers {
        let at = frame(marker.at, fps);
        if at < edit.duration {
            FcpAnchor::at(&mut anchors, at)
                .markers
                .push((at, &marker.name));
        }
    }
    for anchor in anchors {
        let start = anchor.primary.map_or(Time::ZERO, |cut| {
            edit.assets[&cut.media].fcpxml_time(cut.source_in)
        });
        let offset = anchor.range.start;
        let element = if let Some(cut) = anchor.primary {
            fcp_cut(&mut s, edit, cut, 0, frame_time(offset, fps))
        } else {
            writeln!(
                s,
                "<gap name=\"Gap\" offset=\"{}\" start=\"0s\" duration=\"{}\">",
                t(offset),
                t(anchor.range.end - offset)
            )
            .unwrap();
            "gap"
        };
        for (lane, cut) in anchor.connected {
            let child = fcp_cut(
                &mut s,
                edit,
                cut,
                lane,
                start + frame_time(cut.start - offset, fps),
            );
            writeln!(s, "</{child}>").unwrap();
        }
        for (at, name) in anchor.markers {
            writeln!(
                s,
                "<marker start=\"{}\" value=\"{}\"/>",
                fcp_time(start + frame_time(at - offset, fps)),
                xml(name)
            )
            .unwrap();
        }
        writeln!(s, "</{element}>").unwrap();
    }
    s.push_str("</spine></sequence></project></event></library>\n</fcpxml>\n");
    s
}

fn premiere(edit: &Edit, project: &Project) -> Result<String> {
    let name = xml(&project.name);
    let rate = format!(
        "<rate><timebase>{}</timebase><ntsc>FALSE</ntsc></rate>",
        edit.fps
    );
    let (w, h) = (project.canvas.width, project.canvas.height);
    let duration = edit.duration;
    let sample = |w, h| {
        format!(
            "<samplecharacteristics>{rate}<width>{w}</width><height>{h}</height><anamorphic>FALSE</anamorphic><pixelaspectratio>square</pixelaspectratio><fielddominance>none</fielddominance></samplecharacteristics>"
        )
    };
    let mut s = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE xmeml>\n<xmeml version=\"5\"><project><name>{name}</name><children><sequence id=\"sequence-1\"><name>{name}</name><duration>{duration}</duration>{rate}<media>\n"
    );
    let mut files = BTreeSet::new();
    let mut clip = 0;
    for (tag, lanes) in [("video", &edit.picture), ("audio", &edit.sound)] {
        writeln!(s, "<{tag}>").unwrap();
        if tag == "video" {
            writeln!(s, "<format>{}</format>", sample(w, h)).unwrap();
        }
        for cuts in lanes {
            s.push_str("<track>\n");
            for cut in cuts {
                clip += 1;
                let asset = &edit.assets[&cut.media];
                let id = asset.number;
                let name = xml(&cut.name);
                let (start, end) = (cut.start, cut.end);
                let playback_rate = cut.playback_rate();
                if tag == "video" && let Some(trim_end) = cut.speed.source_end {
                    let duration = frame_time(end - start, edit.fps);
                    let travel = Time((duration.0 as f64 * f64::from(playback_rate)).round() as i64);
                    let inferred_end = cut.source_in + travel;
                    // The existing constant-speed remap supplies neither a hold
                    // nor a separately anchored reverse source interval.
                    ensure!(
                        trim_end >= inferred_end,
                        "Premiere XML export does not support a trim-bound hold on clip {:?}",
                        cut.name
                    );
                    ensure!(
                        !cut.speed.reverse || trim_end == inferred_end,
                        "Premiere XML export does not support a shifted reverse source interval on clip {:?}",
                        cut.name
                    );
                }
                let source_in = frame(cut.source_in, edit.fps);
                let source_out =
                    source_in + ((end - start) as f64 * f64::from(playback_rate)).round() as i64;
                let duration = if asset.still {
                    edit.duration
                } else {
                    frame(asset.duration, edit.fps)
                };
                let still = if asset.still {
                    "<stillframe>TRUE</stillframe>"
                } else {
                    ""
                };
                writeln!(s, "<clipitem id=\"clip-{clip}\"><name>{name}</name><enabled>TRUE</enabled><duration>{duration}</duration>{rate}<start>{start}</start><end>{end}</end><in>{source_in}</in><out>{source_out}</out>{still}").unwrap();
                if files.insert(id) {
                    writeln!(s, "<file id=\"file-{id}\"><name>{}</name><pathurl>{}</pathurl>{rate}<duration>{duration}</duration><media>",
                        xml(&asset.name), file_url(&asset.path)).unwrap();
                    if let Some((w, h)) = asset.size {
                        writeln!(s, "<video>{}{still}</video>", sample(w, h)).unwrap();
                    }
                    if asset.has_audio {
                        writeln!(s, "<audio><samplecharacteristics><depth>16</depth><samplerate>{}</samplerate></samplecharacteristics><channelcount>{}</channelcount></audio>",
                            asset.clock.sample_rate, asset.clock.audio_channels).unwrap();
                    }
                    s.push_str("</media></file>\n");
                } else {
                    writeln!(s, "<file id=\"file-{id}\"/>").unwrap();
                }
                writeln!(s, "<sourcetrack><mediatype>{tag}</mediatype><trackindex>1</trackindex></sourcetrack>").unwrap();
                if playback_rate != 1.0 || cut.speed.reverse {
                    writeln!(s, "<filter><effect><name>Time Remap</name><effectid>timeremap</effectid><effecttype>motion</effecttype><mediatype>{tag}</mediatype><parameter><parameterid>speed</parameterid><name>speed</name><value>{}</value></parameter><parameter><parameterid>reverse</parameterid><name>reverse</name><value>{}</value></parameter></effect></filter>",
                        playback_rate * 100.0, if cut.speed.reverse { "TRUE" } else { "FALSE" }).unwrap();
                }
                if let Some(gain) = cut.gain.filter(|&gain| gain != 1.0) {
                    writeln!(s, "<filter><effect><name>Audio Levels</name><effectid>audiolevels</effectid><effectcategory>audio</effectcategory><effecttype>filter</effecttype><mediatype>audio</mediatype><parameter><parameterid>level</parameterid><name>Level</name><value>{gain}</value></parameter></effect></filter>").unwrap();
                }
                s.push_str("</clipitem>\n");
            }
            s.push_str("</track>\n");
        }
        writeln!(s, "</{tag}>").unwrap();
    }
    s.push_str("</media>\n");
    for marker in &project.markers {
        writeln!(
            s,
            "<marker><name>{}</name><in>{}</in><out>-1</out></marker>",
            xml(&marker.name),
            frame(marker.at, edit.fps)
        )
        .unwrap();
    }
    s.push_str("</sequence></children></project></xmeml>\n");
    Ok(s)
}

pub fn export_timeline(
    project: &Project,
    dir: &Path,
    out: &Path,
    format: TimelineFormat,
    fps: u32,
    include_media: bool,
) -> Result<TimelineExport> {
    export_timeline_checked(project, dir, out, format, fps, include_media, || Ok(()))
}

pub fn export_timeline_checked(
    project: &Project,
    dir: &Path,
    out: &Path,
    format: TimelineFormat,
    fps: u32,
    include_media: bool,
    before_publish: impl FnOnce() -> Result<()>,
) -> Result<TimelineExport> {
    super::ensure_output_does_not_replace_project_input(project, dir, out)?;
    if include_media {
        let media_destination = out.with_extension("media");
        super::ensure_output_does_not_replace_project_input(project, dir, &media_destination)?;
    }
    let mut edit = Edit::from_project(project, dir, fps)?;
    let clips = edit.picture.iter().chain(&edit.sound).map(Vec::len).sum();
    let xml_stage = TemporaryPath {
        path: unique_sibling(out, "xml"),
        directory: false,
    };
    let media_directory = if include_media {
        // The XML and its sibling directory form one deliverable. Do not replace an older bundle.
        let destination = out.with_extension("media");
        ensure!(
            absent(out)? && absent(&destination)?,
            "include-media export needs a new XML path and media directory"
        );
        let stage = TemporaryPath {
            path: unique_sibling(&destination, "media"),
            directory: true,
        };
        fs::create_dir(&stage.path)?;
        for asset in edit.assets.values_mut() {
            let original = asset
                .path
                .file_name()
                .context("media path has no filename")?;
            let mut name = std::ffi::OsString::from(format!("{}-", asset.number));
            name.push(original);
            fs::copy(&asset.path, stage.path.join(&name))
                .with_context(|| format!("copy {}", asset.path.display()))?;
            asset.path = std::path::absolute(destination.join(name))?;
        }
        let (text, lost) = serialize(&edit, project, format)?;
        fs::write(&xml_stage.path, text)?;
        edit.warnings.extend(lost);
        before_publish()?;
        publish_bundle(&stage.path, &destination, &xml_stage.path, out, rename_exclusive)?;
        Some(destination)
    } else {
        let (text, lost) = serialize(&edit, project, format)?;
        fs::write(&xml_stage.path, text)?;
        edit.warnings.extend(lost);
        before_publish()?;
        fs::rename(&xml_stage.path, out)?;
        None
    };
    Ok(TimelineExport {
        out: out.to_owned(),
        clips,
        media_directory,
        warnings: edit.warnings.into_iter().collect(),
    })
}

fn publish_bundle(
    media_stage: &Path,
    destination: &Path,
    xml_stage: &Path,
    out: &Path,
    publish_xml: impl FnOnce(&Path, &Path) -> std::io::Result<()>,
) -> Result<()> {
    rename_exclusive(media_stage, destination).context("publish timeline media")?;
    // The published directory is no longer private and may contain another writer's data.
    publish_xml(xml_stage, out).with_context(|| {
        format!("publish timeline XML; media published to {} was not rolled back", destination.display())
    })
}

// A plain rename can replace a file or an empty directory created during copying.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn rename_exclusive(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::ffi::{CString, c_char, c_int, c_uint};

    #[cfg(target_os = "macos")]
    unsafe extern "C" {
        fn renamex_np(from: *const c_char, to: *const c_char, flags: c_uint) -> c_int;
    }
    #[cfg(target_os = "linux")]
    unsafe extern "C" {
        fn renameat2(from_fd: c_int, from: *const c_char, to_fd: c_int, to: *const c_char, flags: c_uint) -> c_int;
    }

    let from = CString::new(from.as_os_str().as_encoded_bytes())?;
    let to = CString::new(to.as_os_str().as_encoded_bytes())?;
    #[cfg(target_os = "macos")]
    let result = {
        const RENAME_EXCL: c_uint = 0x4;
        // SAFETY: Both C strings are live and NUL terminated.
        unsafe { renamex_np(from.as_ptr(), to.as_ptr(), RENAME_EXCL) }
    };
    #[cfg(target_os = "linux")]
    let result = {
        const AT_FDCWD: c_int = -100;
        const RENAME_NOREPLACE: c_uint = 1;
        // SAFETY: Both C strings are live and NUL terminated.
        unsafe { renameat2(AT_FDCWD, from.as_ptr(), AT_FDCWD, to.as_ptr(), RENAME_NOREPLACE) }
    };
    if result == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn rename_exclusive(_from: &Path, _to: &Path) -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}

fn absent(path: &Path) -> Result<bool> {
    match path.symlink_metadata() {
        Ok(_) => Ok(false),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(true),
        Err(error) => Err(error.into()),
    }
}

/// The file text and what this format could not carry beyond `edit.warnings`.
fn serialize(edit: &Edit, project: &Project, format: TimelineFormat) -> Result<(String, Vec<String>)> {
    match format {
        TimelineFormat::Fcpxml => Ok((fcpxml(edit, project), Vec::new())),
        TimelineFormat::Premiere => Ok((premiere(edit, project)?, Vec::new())),
        TimelineFormat::Edl => Ok(edl::write(edit, project)),
        TimelineFormat::Otio => otio::write(edit, project),
    }
}

#[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
mod tests {
    use super::*;

    enum Collision {
        XmlBeforeMedia,
        XmlAfterMedia,
        Media,
    }

    fn bundle_publication_race(collision: Collision) -> Result<()> {
        let root = TemporaryPath {
            path: unique_sibling(&std::env::temp_dir().join("plastic-interchange"), "test"),
            directory: true,
        };
        fs::create_dir(&root.path)?;
        let out = root.path.join("cut.xml");
        let destination = out.with_extension("media");
        assert!(absent(&out)? && absent(&destination)?);

        let media_stage = root.path.join("staged-media");
        fs::create_dir(&media_stage)?;
        fs::write(media_stage.join("1-source.mov"), b"copied media")?;
        let xml_stage = root.path.join("staged.xml");
        fs::write(&xml_stage, b"staged timeline")?;

        match collision {
            Collision::XmlBeforeMedia => fs::write(&out, b"other timeline")?,
            Collision::Media => fs::create_dir(&destination)?,
            Collision::XmlAfterMedia => {}
        }
        let result = publish_bundle(&media_stage, &destination, &xml_stage, &out, |from, to| {
            if matches!(collision, Collision::XmlAfterMedia) {
                assert_eq!(fs::read(destination.join("1-source.mov"))?, b"copied media");
                fs::write(destination.join("new.mov"), b"another writer's data")?;
                fs::write(to, b"other timeline")?;
            }
            rename_exclusive(from, to)
        });
        let err = result.expect_err("publication must report the collision");
        let io = err.downcast_ref::<std::io::Error>().expect("I/O error");
        assert_eq!(io.kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&xml_stage)?, b"staged timeline");
        match collision {
            Collision::Media => {
                assert_eq!(fs::read_dir(&destination)?.count(), 0);
                assert!(absent(&out)?);
                assert_eq!(fs::read(media_stage.join("1-source.mov"))?, b"copied media");
            }
            Collision::XmlBeforeMedia => {
                assert_eq!(fs::read(&out)?, b"other timeline");
                assert!(absent(&media_stage)?);
                assert_eq!(fs::read(destination.join("1-source.mov"))?, b"copied media");
            }
            Collision::XmlAfterMedia => {
                assert_eq!(fs::read(&out)?, b"other timeline");
                assert!(destination.join("new.mov").is_file(), "public media was moved");
                assert_eq!(fs::read(destination.join("new.mov"))?, b"another writer's data");
                assert_eq!(fs::read(destination.join("1-source.mov"))?, b"copied media");
                assert!(absent(&media_stage)?);
                assert!(err.to_string().contains(&destination.display().to_string()), "{err}");
            }
        }
        Ok(())
    }

    #[test]
    fn include_media_preserves_intervening_xml() -> Result<()> {
        bundle_publication_race(Collision::XmlBeforeMedia)
    }

    #[test]
    fn include_media_preserves_intervening_empty_media_directory() -> Result<()> {
        bundle_publication_race(Collision::Media)
    }

    #[test]
    fn include_media_keeps_data_added_after_media_publication() -> Result<()> {
        bundle_publication_race(Collision::XmlAfterMedia)
    }

    /// A one-cut project whose only media is `media`.
    fn one_cut_project(media: &Path) -> Project {
    let project = Project {
        id: "p".into(),
        name: "Source guard".into(),
        canvas: plastic_core::model::Canvas { width: 16, height: 16, fps: 24, sample_rate: 48000 },
        media: [("m".into(), plastic_core::model::Media {
            name: "Source".into(), path: media.to_path_buf(),
            kind: plastic_core::model::MediaKind::Video {
                width: 16, height: 16, duration: Time::from_millis(1000), has_audio: false,
            },
        })].into(),
        tracks: Vec::new(),
        markers: Vec::new(),
        provenance: None,
    };
    let mut project = project;
    project.tracks.push(plastic_core::model::Track {
        id: "track".into(),
        name: "Video".into(),
        kind: plastic_core::model::TrackKind::Video,
        visible: true,
        muted: false,
        locked: false,
        solo: false,
        unsupported: Default::default(),
        items: vec![plastic_core::model::Item {
            id: "cut".into(),
            name: "Source".into(),
            start: Time::ZERO,
            end: Time::from_millis(1000),
            content: Content::Video {
                media: "m".into(),
                src_in: Time::ZERO,
                audio: None,
                audio_source: None,
                look: Default::default(),
                speed: Default::default(),
            },
            hidden: false,
            z_index: 0.0,
            unsupported: Default::default(),
        }],
    });
        project
    }

    #[test]
    fn review_edl_uses_native_fractional_source_frame_numbers() -> Result<()> {
        let root = TemporaryPath {
            path: unique_sibling(&std::env::temp_dir().join("plastic-edl-clock"), "test"), directory: true,
        };
        fs::create_dir(&root.path)?;
        for (fps, rate, label, expected) in [
            (24, "24000/1001", "01:00:00:00", "01:00:00:00 01:00:01:00"),
            (30, "30000/1001", "01:00:00:00", "01:00:00:00 01:00:01:00"),
            (30, "30000/1001", "01:00:00;00", "00:59:56:12 00:59:57:12"),
            (60, "60000/1001", "01:00:00;00", "00:59:56:24 00:59:57:24"),
        ] {
            let media = root.path.join(format!("{fps}-{label}.mov"));
            let output = Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-f", "lavfi", "-i"])
                .arg(format!("color=s=16x16:r={rate}:d=1"))
                .args(["-c:v", "libx264", "-timecode", label]).arg(&media).output()?;
            assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
            let project = one_cut_project(&media);
            let out = media.with_extension("edl");
            export_timeline(&project, &root.path, &out, TimelineFormat::Edl, fps, false)?;
            let text = fs::read_to_string(out)?;
            assert!(text.contains("FCM: NON-DROP FRAME"));
            assert!(text.contains(&format!("{expected} 00:00:00:00 00:00:01:00")), "{label}: {text}");
        }
        Ok(())
    }

    #[test]
    fn review_otio_reports_dropped_clip_audio_level() -> Result<()> {
        use plastic_core::model::Gain;
        let root = TemporaryPath {
            path: unique_sibling(&std::env::temp_dir().join("plastic-otio-volume"), "test"), directory: true,
        };
        fs::create_dir(&root.path)?;
        let media = root.path.join("source.mov");
        let mut project = one_cut_project(&media);
        let asset = project.media.values_mut().next().unwrap();
        let MediaKind::Video { has_audio, .. } = &mut asset.kind else { unreachable!() };
        *has_audio = true;
        let Content::Video { audio, .. } = &mut project.tracks[0].items[0].content else { unreachable!() };
        *audio = Some(Gain { volume: 60, ..Gain::UNITY });
        let out = root.path.join("out.otio");
        let report = export_timeline(&project, &root.path, &out, TimelineFormat::Otio, 24, false)?;
        let warning = "OTIO cannot carry audio levels; clip volume was not exported";
        assert!(report.warnings.iter().any(|text| text == warning));
        let timeline: Value = serde_json::from_slice(&fs::read(out)?)?;
        assert_eq!(timeline["metadata"]["plastic"]["warnings"], serde_json::json!([warning]));
        Ok(())
    }

    #[test]
    fn final_timeline_guard_can_refuse_publication_before_either_output_exists() -> Result<()> {
        let root = TemporaryPath {
            path: unique_sibling(&std::env::temp_dir().join("plastic-interchange-guard"), "test"),
            directory: true,
        };
        fs::create_dir(&root.path)?;
        // The guard runs after validation, so the project needs one real cut; its source lives outside `root`.
        let sources = TemporaryPath {
            path: unique_sibling(&std::env::temp_dir().join("plastic-interchange-guard-src"), "test"),
            directory: true,
        };
        fs::create_dir(&sources.path)?;
        let media = sources.path.join("source.mov");
        fs::write(&media, b"source media")?;
        let project = one_cut_project(&media);
        for include_media in [false, true] {
            let out = root.path.join("delivery.fcpxml");
            let result = export_timeline_checked(&project, &root.path, &out, TimelineFormat::Fcpxml, 24, include_media, || {
                assert!(!out.exists());
                assert!(!out.with_extension("media").exists());
                anyhow::bail!("destination became a source")
            });
            assert_eq!(result.err().unwrap().to_string(), "destination became a source");
            assert_eq!(fs::read_dir(&root.path)?.count(), 0);
        }
        Ok(())
    }

    fn retime_edit() -> Edit {
        let sec = Time::from_millis;
        Edit {
            fps: 24,
            duration: 24,
            picture: Vec::new(),
            sound: Vec::new(),
            assets: [("v".into(), Asset {
                path: "source.mov".into(),
                number: 1,
                name: "Source".into(),
                duration: sec(10_000),
                size: Some((1920, 1080)),
                has_audio: false,
                still: false,
                clock: SourceClock {
                    frame_duration: Time::of_frame(1, 30),
                    timecode_start: sec(3_600_000),
                    audio_channels: 0,
                    sample_rate: 48000,
                },
            })].into(),
            warnings: BTreeSet::new(),
        }
    }

    #[test]
    fn interchange_export_preserves_project_files_and_linked_media() -> Result<()> {
        let root = TemporaryPath {
            path: unique_sibling(&std::env::temp_dir().join("plastic-interchange-input-alias"), "test"),
            directory: true,
        };
        fs::create_dir(&root.path)?;
        let media = root.path.join("original.mov");
        let original = b"linked source media";
        fs::write(&media, original)?;
        let project = one_cut_project(&media);
        for include_media in [false, true] {
            let err = export_timeline(&project, &root.path, &media, TimelineFormat::Fcpxml, 24, include_media)
                .err().expect("interchange XML must not replace linked source media");
            assert!(err.to_string().contains("aliases project input"), "{err:#}");
            assert_eq!(fs::read(&media)?, original);
        }
        let manifest = root.path.join("project.json");
        fs::write(&manifest, b"project manifest")?;
        let err = export_timeline(&project, &root.path, &manifest, TimelineFormat::Fcpxml, 24, false)
            .err().expect("interchange XML must not replace the project manifest");
        assert!(err.to_string().contains("project.json"), "{err:#}");
        assert_eq!(fs::read(&manifest)?, b"project manifest");

        for (format, extension) in [(TimelineFormat::Fcpxml, "fcpxml"), (TimelineFormat::Premiere, "xml")] {
            for include_media in [false, true] {
                let out = root.path.join(format!("delivery-{extension}-{include_media}.{extension}"));
                let exported = export_timeline(&project, &root.path, &out, format, 24, include_media)?;
                assert_eq!(exported.out, out);
                assert!(out.is_file());
                assert_eq!(exported.media_directory.is_some(), include_media);
                if let Some(media_directory) = exported.media_directory {
                    assert!(media_directory.is_dir());
                    assert_eq!(fs::read(media_directory.join("1-original.mov"))?, original);
                }
            }
        }
        Ok(())
    }

    fn retime_cut(rate: f32, reverse: bool, trim_end: i64) -> Cut {
        Cut {
            media: "v".into(),
            name: "Retimed".into(),
            start: 0,
            end: 24,
            source_in: Time::from_millis(2000),
            speed: Speed { rate, reverse, source_end: Some(Time::from_millis(trim_end)), ..Default::default() },
            gain: None,
        }
    }

    #[test]
    fn fcpxml_picture_retime_uses_the_authored_rate_and_holds_at_the_trim_bound() {
        let edit = retime_edit();
        for (reverse, trim_end, points) in [
            (false, 8000, &[(3602, 1, 3602), (3603, 1, 3604)][..]),
            (true, 8000, &[(3602, 1, 3608), (3603, 1, 3606)][..]),
            (false, 3000, &[(3602, 1, 3602), (7205, 2, 3603), (3603, 1, 3603)][..]),
            (true, 3000, &[(3602, 1, 3603), (7205, 2, 3602), (3603, 1, 3602)][..]),
        ] {
            let cut = retime_cut(2.0, reverse, trim_end);
            let mut xml = String::new();
            fcp_cut(&mut xml, &edit, &cut, 0, Time::ZERO);
            let expected: String = points.iter().map(|(n, d, v)| {
                format!("<timept time=\"{n}/{d}s\" value=\"{v}/1s\" interp=\"linear\"/>")
            }).collect();
            assert!(xml.contains(&format!("<timeMap>{expected}</timeMap>")), "{xml}");
        }
    }

    #[test]
    fn fcpxml_sound_advances_at_the_render_rate_past_the_picture_trim_bound() {
        let mut edit = retime_edit();
        edit.assets.get_mut("v").unwrap().has_audio = true;
        let mut cut = retime_cut(1.0, false, 3000);
        cut.end = 48;
        cut.gain = Some(1.0);
        let mut xml = String::new();
        assert_eq!(fcp_cut(&mut xml, &edit, &cut, -1, Time::ZERO), "audio");
        assert!(xml.contains("start=\"3602/1s\" duration=\"48/24s\""), "{xml}");
        assert!(!xml.contains("<timeMap>"), "{xml}"); // 2s..4s at unity.

        cut.speed.rate = 2.0;
        xml.clear();
        fcp_cut(&mut xml, &edit, &cut, -1, Time::ZERO);
        assert!(xml.contains(concat!(
            "<timeMap><timept time=\"3602/1s\" value=\"3602/1s\" interp=\"linear\"/>",
            "<timept time=\"3604/1s\" value=\"3606/1s\" interp=\"linear\"/></timeMap>"
        )), "{xml}"); // 2s..6s at double speed, no hold.
    }

    #[test]
    fn premiere_rejects_picture_retimes_that_need_a_different_interval_or_hold() -> Result<()> {
        let project = Project {
            id: "p".into(),
            name: "Retime".into(),
            canvas: plastic_core::model::Canvas { width: 1920, height: 1080, fps: 24, sample_rate: 48000 },
            media: BTreeMap::new(),
            tracks: Vec::new(),
            markers: Vec::new(),
            provenance: None,
        };
        let mut edit = retime_edit();
        edit.picture = vec![vec![retime_cut(2.0, true, 8000)]];
        // The real interval is 6s..8s, not the 2s..4s written by the old exporter.
        let err = premiere(&edit, &project).expect_err("shifted reverse interval must not silently export");
        assert!(err.to_string().contains("reverse source interval"), "{err}");

        edit.picture = vec![vec![retime_cut(2.0, false, 3000)]];
        let err = premiere(&edit, &project).expect_err("picture hold must not silently export");
        assert!(err.to_string().contains("trim-bound hold"), "{err}");

        edit.picture = vec![vec![retime_cut(2.0, true, 4000)]];
        edit.sound = vec![vec![retime_cut(2.0, false, 3000)]];
        let xml = premiere(&edit, &project)?;
        assert_eq!(xml.matches("<in>48</in><out>96</out>").count(), 2, "{xml}");
        assert!(xml.contains("<parameterid>reverse</parameterid><name>reverse</name><value>TRUE</value>"));
        Ok(())
    }
}

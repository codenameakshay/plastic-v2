use std::ffi::OsString;
use std::fs::{self, File};
use std::io::Write;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use clap::Args;
use plastic_core::{model::{MediaKind, Project}, time::Time};
use plastic_media::probe::{self, Probe, ProbeKind};
use serde_json::{Value, json};

use crate::{TempDir, audio_tools, inspect, media_tools};

#[derive(Args, Default)]
pub struct GrabOptions {
    #[arg(long, conflicts_with = "fps")]
    pub at: Option<f64>,
    #[arg(long)]
    pub fps: Option<f64>,
    #[arg(long, requires = "fps")]
    pub from: Option<f64>,
    #[arg(long, requires = "fps", conflicts_with = "count")]
    pub to: Option<f64>,
    #[arg(long, requires = "fps")]
    pub count: Option<usize>,
    /// Crop an upright picture in pixels: x,y,width,height.
    #[arg(long, value_delimiter = ',', value_name = "X,Y,WIDTH,HEIGHT")]
    pub crop: Vec<u32>,
    #[arg(long, value_parser = clap::value_parser!(u32).range(1..=8192))]
    pub width: Option<u32>,
    #[arg(long, value_parser = clap::value_parser!(u32).range(1..=8192))]
    pub height: Option<u32>,
    #[arg(long, value_parser = ["area", "bicubic", "lanczos"])]
    pub filter: Option<String>,
    #[arg(long, value_parser = ["png", "jpeg", "jpg", "rgba", "rgb", "gray"])]
    pub format: Option<String>,
    #[arg(long)]
    pub quality: Option<f64>,
}

#[derive(Args)]
pub struct MeasureArgs {
    pub file: PathBuf,
    pub media: Option<String>,
    #[arg(long, default_value_t = 0.0)]
    pub at: f64,
    /// Only measure inside this pixel box: x,y,width,height.
    #[arg(long = "box", value_delimiter = ',', value_name = "X,Y,WIDTH,HEIGHT")]
    pub area: Vec<u32>,
    /// Luma (0-255) a pixel must exceed to count as part of the picture.
    #[arg(long, default_value_t = 24)]
    pub threshold: u8,
    /// Report the colour at these pixels: "x,y;x,y".
    #[arg(long)]
    pub points: Option<String>,
}

struct Picture {
    probe: Probe,
    width: u32,
    height: u32,
}

impl Picture {
    fn open(file: &Path) -> Result<Self> {
        let probe = probe::probe(file)?;
        let video = probe.video.as_ref().context("media has no picture")?;
        ensure!(
            video.width > 0 && video.height > 0,
            "media has no picture dimensions"
        );
        Ok(Self {
            width: video.width,
            height: video.height,
            probe,
        })
    }

    fn single_time(&self, file: &Path, at: f64) -> Result<f64> {
        ensure!(
            at.is_finite() && at >= 0.0,
            "source time must be finite and nonnegative"
        );
        if self.probe.duration <= 0.0 {
            return Ok(0.0);
        }
        if !matches!(self.probe.kind, ProbeKind::Image) {
            let fps = self
                .probe
                .video
                .as_ref()
                .context("media has no picture")?
                .avg_fps;
            if at + 1.0 / fps < self.probe.duration {
                return Ok(at);
            }
        }
        let index = probe::pts_index(file)?;
        ensure!(!index.is_empty(), "media has no frames");
        Ok(at.min(index.time(index.len() - 1).secs()).max(0.0))
    }

    fn dimensions(&self, options: &GrabOptions) -> Result<(u32, u32)> {
        let (mut w, mut h) = (self.width, self.height);
        if let [x, y, cw, ch] = options.crop[..] {
            ensure!(
                cw > 0
                    && ch > 0
                    && x.checked_add(cw).is_some_and(|r| r <= w)
                    && y.checked_add(ch).is_some_and(|r| r <= h),
                "--crop must be within the upright picture"
            );
            (w, h) = (cw, ch);
        } else {
            ensure!(options.crop.is_empty(), "--crop needs x,y,width,height");
        }
        let scaled = |n, a, b| {
            (f64::from(n) * f64::from(a) / f64::from(b))
                .round()
                .max(1.0) as u32
        };
        let dimensions = match (options.width, options.height) {
            (Some(x), Some(y)) => (x, y),
            (Some(x), None) => (x, scaled(x, h, w)),
            (None, Some(y)) => (scaled(y, w, h), y),
            (None, None) => (w, h),
        };
        ensure!(
            dimensions.0 <= 8192 && dimensions.1 <= 8192,
            "output size exceeds 8192 pixels per side"
        );
        Ok(dimensions)
    }
}

enum PixelOutput {
    Png,
    Jpeg,
    Raw(&'static str, &'static str, u64),
}

impl PixelOutput {
    fn parse(format: &str) -> Result<Self> {
        Ok(match format {
            "png" => Self::Png,
            "jpg" | "jpeg" => Self::Jpeg,
            "rgb" => Self::Raw("rgb24", "rgb", 3),
            "rgba" => Self::Raw("rgba", "rgba", 4),
            "gray" => Self::Raw("gray", "gray", 1),
            _ => bail!("unknown frame format {format:?}"),
        })
    }

    fn extension(&self) -> &str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::Raw(_, ext, _) => ext,
        }
    }
}

pub fn grab(file: &Path, out: Option<PathBuf>, options: GrabOptions) -> Result<Value> {
    let picture = Picture::open(file)?;
    let (w, h) = picture.dimensions(&options)?;
    let run = options.fps.is_some();
    let format = if let Some(format) = options.format.as_deref() {
        format
    } else if run {
        "rgb"
    } else {
        out.as_deref()
            .and_then(Path::extension)
            .and_then(|ext| ext.to_str())
            .unwrap_or("png")
    };
    let format = format.to_ascii_lowercase();
    let output = PixelOutput::parse(&format)?;
    ensure!(
        !run || matches!(output, PixelOutput::Raw(..)),
        "a frame run needs rgb, rgba, or gray format"
    );
    ensure!(!run || out.is_some(), "a frame run needs --out");
    ensure!(
        options.quality.is_none() || matches!(output, PixelOutput::Jpeg),
        "--quality is for JPEG only"
    );
    ensure!(
        options.quality.is_none_or(|q| (0.0..=1.0).contains(&q)),
        "--quality must be 0 to 1"
    );
    let mut frame = None;
    let (from, count) = if let Some(fps) = options.fps {
        ensure!(
            fps.is_finite() && (0.001..=240.0).contains(&fps),
            "--fps must be 0.001 to 240"
        );
        ensure!(picture.probe.duration > 0.0, "a frame run needs a video");
        let from = options.from.unwrap_or(0.0);
        ensure!(
            from.is_finite() && from >= 0.0 && from < picture.probe.duration,
            "frame run start must be within the video"
        );
        let count = match (options.count, options.to) {
            (Some(n), None) => n,
            (None, Some(to)) if to.is_finite() && to > from => {
                ((to - from) * fps).round().max(1.0) as usize
            }
            _ => bail!("a frame run needs --count or --to after --from"),
        };
        ensure!(
            (1..=100_000).contains(&count),
            "frame count must be 1 to 100000"
        );
        (from, count)
    } else if picture.probe.kind == probe::ProbeKind::Video {
        let at = options.at.unwrap_or(0.0);
        let at = Time::try_from_secs(at).filter(|_| at >= 0.0)
            .context("source time must be finite and nonnegative")?;
        let index = probe::pts_index_cached(file)?;
        let selected = index.nearest(at);
        let seek = index.keyframe_at_or_before(selected);
        frame = Some((index.pts[selected], (seek > 0).then(|| index.seek_position(seek))));
        (index.time(selected).secs(), 1)
    } else {
        (picture.single_time(file, options.at.unwrap_or(0.0))?, 1)
    };
    let out = out.unwrap_or_else(|| {
        let stem = file.file_stem().unwrap_or_default().to_string_lossy();
        let time = if frame.is_some() { format!("{from:.9}") } else { format!("{from:.2}") };
        PathBuf::from(format!("{stem}-{time}.{}", output.extension()))
    });
    let stdout = out == Path::new("-");
    let stage = if stdout {
        TempDir::new()?
    } else {
        let parent = match out.parent().filter(|dir| !dir.as_os_str().is_empty()) {
            Some(dir) => {
                fs::create_dir_all(dir).with_context(|| format!("create {}", dir.display()))?;
                dir
            }
            None => Path::new("."),
        };
        TempDir::new_in(parent)?
    };
    let staged = stage.0.join(format!("frames.{}", output.extension()));
    let mut filters = Vec::new();
    if let Some((pts, _)) = &frame {
        // Seeking by seconds can skip past the requested frame, especially
        // between source timestamps. Compare in the original stream clock.
        filters.push(format!("trim=start_pts={pts}:end_pts={}", pts.saturating_add(1)));
    }
    if let Some(fps) = options.fps {
        filters.push(format!("fps={fps}:eof_action=pass"));
    }
    if let [x, y, cw, ch] = options.crop[..] {
        filters.push(format!("crop={cw}:{ch}:{x}:{y}:exact=1"));
    }
    let filter = options.filter.as_deref().unwrap_or("bicubic");
    filters.push(format!("scale={w}:{h}:flags={filter}"));
    let mut args: Vec<OsString> = ["-v", "error"].map(OsString::from).into();
    if let Some((_, seek)) = frame {
        args.push("-copyts".into());
        if let Some(seek) = seek {
            args.extend(["-noaccurate_seek", "-seek_timestamp", "1", "-ss"].map(OsString::from));
            args.push(seek.into());
        }
    } else if from > 0.0 {
        // Seeking a single-image input, even to 0, drops its only frame.
        args.extend(["-ss".into(), format!("{:.6}", (from * 1e6).floor() / 1e6).into()]);
    }
    args.extend([
        "-i".into(),
        file.into(),
        "-map".into(),
        "0:v:0".into(),
        "-an".into(),
        "-vf".into(),
        filters.join(",").into(),
        "-frames:v".into(),
        count.to_string().into(),
        "-threads".into(),
        "1".into(),
    ]);
    match output {
        PixelOutput::Raw(pix, ..) => {
            args.extend(["-f", "rawvideo", "-pix_fmt", pix].map(OsString::from))
        }
        PixelOutput::Png => args.extend(["-c:v", "png", "-update", "1"].map(OsString::from)),
        PixelOutput::Jpeg => {
            let q = 31 - (29.0 * options.quality.unwrap_or(1.0)).round() as u32;
            args.extend(["-c:v", "mjpeg", "-q:v"].map(OsString::from));
            args.push(q.to_string().into());
            args.extend(["-update", "1"].map(OsString::from));
        }
    }
    args.push(staged.clone().into());
    media_tools::ffmpeg(args).context("decode source frames")?;
    let bytes = fs::metadata(&staged)
        .context("no source frames decoded")?
        .len();
    ensure!(bytes > 0, "no source frames decoded");
    let frames = match output {
        PixelOutput::Raw(_, _, channels) => bytes / (u64::from(w) * u64::from(h) * channels),
        _ => 1,
    };
    if stdout {
        std::io::copy(&mut File::open(staged)?, &mut std::io::stdout().lock())?;
        return Ok(Value::Null);
    }
    fs::rename(staged, &out).with_context(|| format!("publish {}", out.display()))?;
    Ok(
        json!({ "out": out, "at": (!run).then_some(from), "from": run.then_some(from),
        "fps": options.fps, "format": format, "width": w, "height": h, "count": frames, "bytes": bytes }),
    )
}

pub fn levels(file: &Path, at: Option<f64>) -> Result<Value> {
    let picture = Picture::open(file)?;
    let time = picture.single_time(file, at.unwrap_or(picture.probe.duration / 2.0))?;
    let scratch = TempDir::new()?;
    let out = scratch.0.join("luma.gray");
    grab(
        file,
        Some(out.clone()),
        GrabOptions {
            at: Some(time),
            format: Some("gray".into()),
            ..GrabOptions::default()
        },
    )?;
    let mut bins = [0usize; 256];
    let pixels = fs::read(out)?;
    for value in &pixels {
        bins[usize::from(*value)] += 1;
    }
    let deciles: Vec<_> = (0..=10)
        .map(|i| {
            let rank = (pixels.len() - 1) * i / 10;
            let mut cumulative = 0;
            let bin = bins
                .iter()
                .position(|n| {
                    cumulative += n;
                    cumulative > rank
                })
                .unwrap_or(255);
            bin as f64 / 255.0
        })
        .collect();
    Ok(json!({ "media": file, "at": time, "deciles": deciles }))
}

/// `x,y,w,h` from `--box`.
pub fn parse_box(parts: &[u32], (fw, fh): (u32, u32)) -> Result<[u32; 4]> {
    let [x, y, w, h] = *parts else { bail!("--box needs x,y,width,height") };
    ensure!(
        w > 0 && h > 0 && x.checked_add(w).is_some_and(|r| r <= fw) && y.checked_add(h).is_some_and(|b| b <= fh),
        "--box {x},{y},{w},{h} is outside the {fw}x{fh} frame"
    );
    Ok([x, y, w, h])
}

/// `x,y;x,y` from `--points`.
pub fn parse_points(text: &str) -> Result<Vec<(u32, u32)>> {
    text.split(';').filter(|p| !p.trim().is_empty()).map(|p| {
        let (x, y) = p.split_once(',').with_context(|| format!("point {p:?} needs x,y"))?;
        Ok((x.trim().parse().with_context(|| format!("point {p:?}: bad x"))?, y.trim().parse().with_context(|| format!("point {p:?}: bad y"))?))
    }).collect()
}

/// Bright-pixel bounds, mean colour and point colours of an RGBA frame. Alpha is composited on black.
pub fn measure_pixels(rgba: &[u8], (fw, fh): (u32, u32), area: Option<[u32; 4]>, threshold: u8, points: &[(u32, u32)]) -> Result<Value> {
    ensure!(fw > 0 && fh > 0, "frame dimensions must be positive");
    let expected = (fw as usize)
        .checked_mul(fh as usize)
        .and_then(|n| n.checked_mul(4))
        .unwrap_or(usize::MAX);
    ensure!(rgba.len() == expected, "rgba buffer size {} does not match {fw}x{fh} frame", rgba.len());
    let [bx, by, bw, bh] = area.unwrap_or([0, 0, fw, fh]);
    ensure!(
        bw > 0 && bh > 0 && bx.checked_add(bw).is_some_and(|r| r <= fw) && by.checked_add(bh).is_some_and(|b| b <= fh),
        "--box {bx},{by},{bw},{bh} is outside the {fw}x{fh} frame"
    );
    let hex = |p: &[u8]| {
        let a = u32::from(p[3]);
        let c = |v: u8| (u32::from(v) * a + 127) / 255;
        format!("#{:02x}{:02x}{:02x}", c(p[0]), c(p[1]), c(p[2]))
    };
    let at = |x: u32, y: u32| &rgba[((y as usize) * (fw as usize) + (x as usize)) * 4..][..4];
    let (mut sum, mut min, mut max) = ([0u64; 3], (u32::MAX, u32::MAX), (0u32, 0u32));
    let mut bright = 0u64;
    for y in by..by + bh {
        for x in bx..bx + bw {
            let p = at(x, y);
            let a = u64::from(p[3]);
            let rgb = [0, 1, 2].map(|i| (u64::from(p[i]) * a + 127) / 255);
            for i in 0..3 { sum[i] += rgb[i]; }
            let luma = (2126 * rgb[0] + 7152 * rgb[1] + 722 * rgb[2]) / 10_000;
            if luma > u64::from(threshold) {
                bright += 1;
                (min, max) = ((min.0.min(x), min.1.min(y)), (max.0.max(x), max.1.max(y)));
            }
        }
    }
    let n = u64::from(bw) * u64::from(bh);
    let mean = format!("#{:02x}{:02x}{:02x}", (sum[0] + n / 2) / n, (sum[1] + n / 2) / n, (sum[2] + n / 2) / n);
    let bounds = (bright > 0).then(|| json!({ "x": min.0, "y": min.1, "width": max.0 - min.0 + 1, "height": max.1 - min.1 + 1 }));
    let colors = points.iter().map(|&(x, y)| {
        ensure!(x < fw && y < fh, "point {x},{y} is outside the {fw}x{fh} frame");
        Ok(json!({ "x": x, "y": y, "color": hex(at(x, y)) }))
    }).collect::<Result<Vec<_>>>()?;
    Ok(json!({
        "width": fw, "height": fh, "box": { "x": bx, "y": by, "width": bw, "height": bh }, "threshold": threshold,
        "bounds": bounds, "bright_pixels": bright, "mean_color": mean, "points": colors,
    }))
}

/// Decode one native-size frame and measure it: `plastic media measure`.
pub fn measure(file: &Path, at: f64, area: &[u32], threshold: u8, points: Option<&str>) -> Result<Value> {
    let picture = Picture::open(file)?;
    let time = picture.single_time(file, at)?;
    let size = (picture.width, picture.height);
    let area = if area.is_empty() { None } else { Some(parse_box(area, size)?) };
    let points = points.map(parse_points).transpose()?.unwrap_or_default();
    for &(x, y) in &points {
        ensure!(x < size.0 && y < size.1, "point {x},{y} is outside the {}x{} frame", size.0, size.1);
    }
    let scratch = TempDir::new()?;
    let out = scratch.0.join("frame.rgba");
    let grabbed = grab(file, Some(out.clone()), GrabOptions { at: Some(time), format: Some("rgba".into()), ..GrabOptions::default() })?;
    let rgba = fs::read(out)?;
    ensure!(rgba.len() == (size.0 as usize) * (size.1 as usize) * 4, "decoded frame has an unexpected size");
    let mut report = measure_pixels(&rgba, size, area, threshold, &points)?;
    report["media"] = json!(file);
    report["at"] = grabbed["at"].clone();
    Ok(report)
}

pub fn sheet(
    project: &Path,
    media: &[String],
    grid: bool,
    columns: usize,
    width: u32,
    out: &Path,
) -> Result<Value> {
    ensure!(
        (1..=24).contains(&columns) && (1..=2048).contains(&width),
        "invalid sheet columns or tile width"
    );
    let p = Project::load(project)?;
    let ids: Vec<_> = if media.is_empty() {
        p.media
            .iter()
            .filter(|(_, m)| matches!(m.kind, MediaKind::Image { .. } | MediaKind::Video { .. }))
            .map(|(id, _)| id.as_str())
            .collect()
    } else {
        media.iter().map(String::as_str).collect()
    };
    ensure!(
        (1..=200).contains(&ids.len()),
        "media sheet needs 1 to 200 photos or videos"
    );
    let scratch = TempDir::new()?;
    let mut frames = Vec::new();
    let mut labels = Vec::new();
    for id in ids {
        let file = audio_tools::source_file(&p, project, id)?;
        let picture = Picture::open(&file)?;
        let frame = scratch.0.join(format!("{}.png", frames.len()));
        let mut filter = format!("scale={width}:-1:flags=area");
        if grid {
            filter.push_str(",drawgrid=w=iw/10:h=ih/10:t=1:c=white@0.45,drawgrid=w=iw/2:h=ih/2:t=2:c=white@0.85");
        }
        // Input seeking, even to 0 s, skips a photo's only frame.
        let seek: Vec<OsString> = if picture.probe.kind == probe::ProbeKind::Image {
            Vec::new()
        } else {
            let at = picture.single_time(&file, picture.probe.duration / 2.0)?;
            vec!["-ss".into(), format!("{at:.9}").into()]
        };
        media_tools::ffmpeg([OsString::from("-v"), "error".into()].iter().chain(&seek).cloned().chain([
            "-i".into(),
            file.clone().into(),
            "-an".into(),
            "-vf".into(),
            filter.into(),
            "-frames:v".into(),
            "1".into(),
            "-threads".into(),
            "1".into(),
            "-update".into(),
            "1".into(),
            frame.clone().into(),
        ]))?;
        labels.push(
            file.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
        );
        frames.push(frame);
    }
    let columns = columns.min(frames.len());
    inspect::contact_sheet(&frames, &labels, columns, width, out)?;
    Ok(
        json!({ "out": out, "media": labels, "columns": columns, "rows": frames.len().div_ceil(columns) }),
    )
}

/// A bare file has no project, so its matte cache lives in a throwaway project that is deleted afterwards.
fn scratch_project_for(args: &mut crate::agent_cli::MatteArgs) -> Result<Option<TempDir>> {
    if args.media.is_some() {
        return Ok(None);
    }
    let file = PathBuf::from(crate::shellexpand_home(&args.project.to_string_lossy()));
    ensure!(file.is_file(), "give a project and media, or the path to an image or video file");
    let scratch = TempDir::new()?;
    let dir = scratch.0.join("scratch.plastic");
    let track = |name: &str, kind| plastic_core::model::Track {
        id: name.into(), name: name.into(), kind, visible: true, muted: false, items: vec![],
        locked: false, solo: false, unsupported: Default::default(),
    };
    Project {
        id: "scratch".into(), name: "scratch".into(),
        canvas: plastic_core::model::Canvas { width: 1920, height: 1080, fps: 30, sample_rate: 48_000 },
        media: Default::default(), markers: Default::default(), provenance: None,
        tracks: vec![track("Video", plastic_core::model::TrackKind::Video)],
    }.save_new(&dir)?;
    args.media = Some(file.to_string_lossy().into_owned());
    args.project = dir;
    Ok(Some(scratch))
}

fn matte_source(args: &mut crate::agent_cli::MatteArgs) -> Result<(PathBuf, Option<String>)> {
    args.project = crate::library::resolve_arg(&crate::shellexpand_home(&args.project.to_string_lossy()))?
        .canonicalize()?;
    ensure_outside_library(&args.project)?;
    let project = Project::load(&args.project)?;
    let source = audio_tools::resolve_source(&project, &args.project, args.media.as_deref().context("missing media")?)?;
    let name = source.id.map(|id| project.media[id].name.clone());
    Ok((source.path, name))
}

fn delivery_name(label: &Path, suffix: &str) -> Result<PathBuf> {
    let stem = label.file_stem().unwrap_or_default().to_string_lossy();
    let stem = stem.replace(['\\', '/'], "_").replace("..", "_");
    let stem = stem.trim_start_matches(['-', '.']).trim_end_matches('.');
    let stem = if stem.is_empty() { "media" } else { stem };
    Ok(std::env::current_dir()?.join(format!("{stem}{suffix}")))
}

fn output_parent(out: &Path) -> &Path {
    out.parent().filter(|dir| !dir.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."))
}

fn ensure_outside_library(dir: &Path) -> Result<()> {
    let [parent, name] = plastic_core::format_ids::LIBRARY_DIR;
    let library = std::env::var_os("HOME").map(|home| Path::new(&home).join(parent).join(name));
    ensure!(
        !dir.ancestors().any(|p| named_under(p, parent, name))
            && !library.as_ref().is_some_and(|root| inside_directory(dir, root)),
        "matte must not write inside the reference editor's project library"
    );
    Ok(())
}

fn named_under(path: &Path, parent: &str, name: &str) -> bool {
    path.file_name().is_some_and(|part| part.eq_ignore_ascii_case(name))
        && path.parent().and_then(Path::file_name).is_some_and(|part| part.eq_ignore_ascii_case(parent))
}

fn same_file(a: &fs::Metadata, b: &fs::Metadata) -> bool {
    (a.dev(), a.ino()) == (b.dev(), b.ino())
}

fn resolve_matte_parent(parent: &Path) -> Result<PathBuf> {
    use std::io::ErrorKind;
    use std::path::Component;

    let abs = if parent.is_absolute() {
        parent.to_path_buf()
    } else {
        std::env::current_dir()
            .context("resolve matte output directory")?
            .join(parent)
    };
    let components: Vec<Component<'_>> = abs.components().collect();
    let mut existing = PathBuf::new();
    let mut suffix_start = components.len();
    for (idx, component) in components.iter().enumerate() {
        let mut candidate = existing.clone();
        candidate.push(component.as_os_str());
        match fs::metadata(&candidate) {
            Ok(meta) => {
                ensure!(meta.is_dir(), "matte output parent is not a directory: {}", candidate.display());
                existing = candidate;
            }
            Err(error) if error.kind() == ErrorKind::NotFound => {
                match fs::symlink_metadata(&candidate) {
                    Ok(_) => bail!("matte output parent contains a broken symlink: {}", candidate.display()),
                    Err(err) if err.kind() == ErrorKind::NotFound => {
                        suffix_start = idx;
                        break;
                    }
                    Err(err) => return Err(err).context("resolve matte output directory"),
                }
            }
            Err(error) => return Err(error).context("resolve matte output directory"),
        }
    }
    ensure!(!existing.as_os_str().is_empty(), "resolve matte output directory");
    let mut resolved = existing.canonicalize().context("resolve matte output directory")?;
    for component in components[suffix_start..].iter().copied() {
        match component {
            Component::Normal(part) => resolved.push(part),
            Component::CurDir => {}
            Component::ParentDir => bail!("matte output directory must not use '..' after a missing folder"),
            Component::RootDir | Component::Prefix(_) => bail!("invalid matte output directory"),
        }
    }
    Ok(resolved)
}

fn inside_directory(path: &Path, root: &Path) -> bool {
    if let Ok(root_meta) = root.metadata() {
        return path.ancestors().any(|dir| dir.metadata().is_ok_and(|m| same_file(&m, &root_meta)));
    }
    resolve_matte_parent(root).is_ok_and(|resolved_root| path.starts_with(resolved_root))
}

/// The project folder the command was given counts as the caller's own space, except its state and nested projects.
fn in_own_project(dir: &Path, out: &Path, project: Option<&Path>, plastic_library: &Path) -> Result<bool> {
    let Some(root) = project.and_then(|p| p.canonicalize().ok()) else {
        return Ok(false);
    };
    if !root.join("project.json").symlink_metadata().is_ok_and(|m| m.is_file())
        || inside_directory(plastic_library, &root)
    {
        return Ok(false);
    }
    let Ok(rest) = dir.strip_prefix(&root) else {
        return Ok(false);
    };
    ensure!(
        !rest.components().any(|c| c.as_os_str().to_string_lossy().eq_ignore_ascii_case(".plastic")),
        "matte output must not replace a cache file"
    );
    ensure!(
        !dir.ancestors()
            .take_while(|p| *p != root.as_path())
            .any(|p| p.join("project.json").symlink_metadata().is_ok_and(|m| m.is_file())),
        "matte output must not write inside another project"
    );
    if dir == root {
        let name = out.file_name().context("matte output needs a filename")?.to_string_lossy();
        ensure!(
            !name.eq_ignore_ascii_case("project.json"),
            "matte output must not replace project.json"
        );
        ensure!(
            !name.starts_with('.')
                && !name.eq_ignore_ascii_case("timeline.tsx")
                && !name.eq_ignore_ascii_case("transcript.json"),
            "matte output must not replace project state"
        );
    }
    Ok(true)
}

fn check_matte_output_in(out: &Path, source: Option<&Path>, plastic_library: &Path, project: Option<&Path>) -> Result<()> {
    let dir = resolve_matte_parent(output_parent(out))?;
    ensure_outside_library(&dir)?;
    if !in_own_project(&dir, out, project, plastic_library)? {
        ensure!(!inside_directory(&dir, plastic_library),
            "matte must not write delivery files inside the Plastic library");
    }
    ensure!(!dir.ancestors().any(|p| ["image-mattes", "video-mattes", "matte-media"]
        .iter().any(|name| named_under(p, ".plastic", name))),
        "matte output must not replace a cache file");
    match out.symlink_metadata() {
        Ok(dest) => {
            ensure!(!dest.is_symlink(), "matte output must not be a symlink");
            ensure!(dest.is_file(), "matte output must be a regular file");
            if let Some(source) = source {
                ensure!(!same_file(&dest, &source.metadata()?), "matte output must not replace its source");
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error).context("inspect matte output"),
    }
    Ok(())
}

pub(super) fn check_matte_output(out: &Path, source: Option<&Path>, project: Option<&Path>) -> Result<()> {
    check_matte_output_in(out, source, &crate::library::library_root(None), project)
}

fn with_matte_output_in(
    out: Option<PathBuf>, filename: &str, source: &Path, plastic_library: &Path, project: Option<&Path>,
    render: impl FnOnce(PathBuf) -> Result<Value>,
) -> Result<Value> {
    if let Some(path) = &out {
        check_matte_output_in(path, Some(source), plastic_library, project)?;
    }
    crate::agent_cli::with_output(out, filename, |out| {
        check_matte_output_in(&out, Some(source), plastic_library, project)?;
        let parent = output_parent(&out).canonicalize()?;
        let stage = TempDir::new_in(&parent).context("stage matte output")?;
        let staged = stage.0.join(out.file_name().context("matte output needs a filename")?);
        let mut report = render(staged.clone())?;
        check_matte_output_in(&out, Some(source), plastic_library, project)?;
        ensure!(parent == output_parent(&out).canonicalize()?, "matte output directory changed");
        fs::rename(staged, &out).context("publish matte output")?;
        report["out"] = json!(out);
        Ok(report)
    })
}

fn with_matte_output(
    out: Option<PathBuf>, filename: &str, source: &Path, project: Option<&Path>,
    render: impl FnOnce(PathBuf) -> Result<Value>,
) -> Result<Value> {
    with_matte_output_in(out, filename, source, &crate::library::library_root(None), project, render)
}

fn legacy_matte(mut args: crate::agent_cli::MatteArgs, source: &Path, cutout: bool) -> Result<Value> {
    let out = args.out.take();
    let project = args.project.clone();
    with_matte_output(out, if cutout { "cutout.png" } else { "matte.mkv" }, source, Some(&project), |staged| {
        media_tools::state_dir(&args.project, "matte-media", true)?;
        // Bind the legacy generator to the same source checked at publication.
        args.media = Some(source.canonicalize()?.to_str().context("matte source path is not UTF-8")?.into());
        args.out = Some(staged);
        crate::agent_cli::matte(args, cutout)
    })
}

pub fn cutout(args: crate::agent_cli::MatteArgs) -> Result<Value> {
    cutout_with_defaults(args, true)
}

fn cutout_with_defaults(mut args: crate::agent_cli::MatteArgs, cli: bool) -> Result<Value> {
    let _scratch = scratch_project_for(&mut args)?;
    let (source, name) = matte_source(&mut args)?;
    let kind = crate::probe_media_kind(&source)?;
    // MCP callers can also extract a single cutout at a video timestamp.
    ensure!(
        matches!(kind, MediaKind::Image { .. }) || (!cli && matches!(kind, MediaKind::Video { .. })),
        "media cutout requires a still image; use media matte for video"
    );
    if cli && args.out.is_none() {
        args.out = Some(delivery_name(name.as_deref().map_or(&source, Path::new), "-cutout.png")?);
    }
    legacy_matte(args, &source, true)
}

pub fn matte(args: crate::agent_cli::MatteArgs) -> Result<Value> {
    matte_with_defaults(args, true)
}

pub fn matte_for_mcp(args: crate::agent_cli::MatteArgs, cutout: bool) -> Result<Value> {
    if cutout {
        cutout_with_defaults(args, false)
    } else {
        matte_with_defaults(args, false)
    }
}

fn matte_with_defaults(mut args: crate::agent_cli::MatteArgs, cli: bool) -> Result<Value> {
    let _scratch = scratch_project_for(&mut args)?;
    let (source, name) = matte_source(&mut args)?;
    let kind = crate::probe_media_kind(&source)?;
    let project_delivery = cli && args.out.is_none() && name.is_some();
    if cli && args.out.is_none() && name.is_none() {
        args.out = Some(delivery_name(&source, if matches!(kind, MediaKind::Image { .. }) {
            "-matte.png"
        } else {
            "-matte.mp4"
        })?);
    }
    if let Some(out) = &args.out {
        check_matte_output(out, Some(&source), Some(&args.project))?;
    }
    if let MediaKind::Image { width, height } = kind {
        return still_matte(args, &source, width, height, project_delivery);
    }
    if !matches!(kind, MediaKind::Video { .. })
        || args.out.as_ref().is_some_and(|out| out.extension().is_none_or(|ext| ext != "mp4"))
    {
        return legacy_matte(args, &source, false);
    }
    if args.to.is_none() {
        args.to = Some(probe::probe(&source)?.duration);
    }
    ensure!(
        args.to.unwrap_or_default() - args.from.unwrap_or_default() <= 300.0,
        "select at most 300 seconds for a video matte with --from and --to"
    );
    let source = source.canonicalize()?;
    if project_delivery {
        return cached_video_matte(args, &source);
    }
    let out = args.out.take();
    let project = args.project.clone();
    with_matte_output(out, "matte.mp4", &source, Some(&project), |staged| video_matte(args, &source, &staged))
}

fn cached_video_matte(args: crate::agent_cli::MatteArgs, source: &Path) -> Result<Value> {
    use sha2::{Digest, Sha256};

    let stamp = media_tools::source_stamp(source).context("matte source is not a file")?;
    let subject = args.subject.into_matte_subject();
    let mut key = Sha256::new();
    key.update(serde_json::to_vec(&(
        "video-mp4-v1", source, stamp, args.from.unwrap_or_default(), args.to, args.fast, args.occlusion, subject,
    ))?);
    key.update(fs::read(crate::repo_root().join("tools/matte/matte.swift"))?);
    let cache = media_tools::state_dir(&args.project, "video-mattes", true)?
        .context("missing video matte cache")?;
    let key = hex::encode(key.finalize());
    let video = cache.join(format!("{key}.mp4"));
    let receipt = cache.join(format!("{key}.json"));
    let lock = File::options().write(true).create(true).truncate(false).open(cache.join(format!("{key}.lock")))?;
    lock.lock()?;
    ensure!(media_tools::source_stamp(source) == Some(stamp), "source changed while making its matte");
    let old = (!args.force).then(|| read_matte_cache(&video, &receipt)).flatten();
    let mut report = if let Some(mut report) = old {
        report["cached"] = json!(true);
        report
    } else {
        let stage = TempDir::new_in(&cache)?;
        let staged = stage.0.join("matte.mp4");
        let mut report = video_matte(args, source, &staged)?;
        ensure!(media_tools::source_stamp(source) == Some(stamp), "source changed while making its matte");
        publish_matte_cache(&staged, &video, &receipt, &report)?;
        report["cached"] = json!(false);
        report
    };
    report["out"] = json!(video);
    Ok(report)
}

#[derive(serde::Deserialize, serde::Serialize)]
struct MatteReceipt {
    stamp: media_tools::FileStamp,
    report: Value,
}

fn read_matte_cache(file: &Path, receipt: &Path) -> Option<Value> {
    let metadata = file.symlink_metadata().ok()?;
    if !metadata.is_file() || !metadata.permissions().readonly() || !receipt.symlink_metadata().ok()?.is_file() {
        return None;
    }
    let record: MatteReceipt = serde_json::from_slice(&fs::read(receipt).ok()?).ok()?;
    (media_tools::source_stamp(file) == Some(record.stamp) && record.report.is_object()).then_some(record.report)
}

fn publish_matte_cache(staged: &Path, file: &Path, receipt: &Path, report: &Value) -> Result<()> {
    let mut perms = staged.metadata()?.permissions();
    perms.set_readonly(true);
    fs::set_permissions(staged, perms)?;
    fs::rename(staged, file).context("publish cached matte")?;
    let stamp = media_tools::source_stamp(file).context("missing cached matte")?;
    let record = MatteReceipt { stamp, report: report.clone() };
    crate::agent_install::atomic_write(receipt, &serde_json::to_vec(&record)?)
}

fn video_matte(mut args: crate::agent_cli::MatteArgs, source: &Path, out: &Path) -> Result<Value> {
    let stamp = media_tools::source_stamp(source).context("matte source is not a file")?;
    let scratch = TempDir::new()?;
    let lossless = scratch.0.join("mask.mkv");
    let scaling = if args.occlusion { "neighbor" } else { "bicubic" };
    let scale = format!(
        "scale=w='min(iw,1920)':h='min(ih,1080)':force_original_aspect_ratio=decrease:force_divisible_by=2:flags={scaling},setsar=1"
    );
    let clock = probe::pts_index(source)?;
    let rate = clock.pts.windows(2).next()
        .and_then(|pair| pair[1].checked_sub(pair[0]))
        .filter(|&step| step > 0 && clock.pts.windows(2).all(|pair| pair[1].checked_sub(pair[0]) == Some(step)))
        .map(|step| format!("{}/{}", clock.time_base.1, i128::from(clock.time_base.0) * i128::from(step)));
    args.out = Some(lossless.clone());
    let mut report = legacy_matte(args, source, false)?;
    report.as_object_mut().context("missing video matte report")?.remove("out");
    let mut final_duration = None;
    let (filter, time_base) = if rate.is_none() && clock.len() > 1 {
        let first = report["first"].as_f64().context("matte report has no source start")?;
        let frames = report["frames"].as_u64().context("matte report has no frame count")?;
        let first = clock.nearest(plastic_core::time::Time(
            (first * plastic_core::time::FLICKS_PER_SEC as f64).round() as i64,
        ));
        let end = first.checked_add(usize::try_from(frames)?).context("matte frame count overflow")?;
        let pts = clock.pts.get(first..end).context("matte range exceeds source frames")?;
        let (&start, &last) = pts.first().zip(pts.last()).context("matte range is empty")?;
        let ticks = |a, b| (i128::from(a) - i128::from(b)) * i128::from(clock.time_base.0);
        if let Some(&next) = clock.pts.get(end) {
            final_duration = Some(format!("setts=duration='if(eq(N,{}),{},DURATION)'", frames - 1, ticks(next, last)));
        }
        let timing = scratch.0.join("timing.txt");
        let mut commands = std::io::BufWriter::new(File::create(&timing).context("stage matte timestamps")?);
        // Drive sendcmd by frame ordinal, not by the rounded Matroska PTS.
        for (n, &pt) in pts.iter().enumerate() {
            let at = (n as f64 - 0.5).max(0.0);
            let tick = ticks(pt, start);
            writeln!(commands, "{at} setpts@retime expr {tick};").context("write matte timestamp")?;
        }
        commands.flush().context("flush matte timestamps")?;
        let timing = timing.to_str().context("matte timing path is not UTF-8")?
            .replace('\\', "\\\\").replace('\'', "'\\''").replace(':', "\\:");
        let time_base = format!("1/{}", clock.time_base.1);
        (format!("{scale},settb=1/1,setpts=N,sendcmd=f='{timing}',settb={time_base},setpts@retime=0"), time_base)
    } else {
        (scale, "1:1000".to_owned())
    };
    let mut ffmpeg = vec![
        Path::new("-v"), Path::new("error"), Path::new("-i"), &lossless,
        Path::new("-vf"), Path::new(&filter), Path::new("-an"),
        Path::new("-c:v"), Path::new("libx264"), Path::new("-crf"), Path::new("0"),
        Path::new("-pix_fmt"), Path::new("yuv420p"),
        Path::new("-movflags"), Path::new("+faststart"),
    ];
    if let Some(rate) = &rate {
        // Matroska rounded the lossless intermediate to milliseconds.
        // Use the original exact clock for constant-rate video.
        ffmpeg.extend([Path::new("-r"), Path::new(rate), Path::new("-fps_mode"), Path::new("cfr")]);
    } else {
        ffmpeg.extend([
            Path::new("-fps_mode"), Path::new("passthrough"),
            Path::new("-enc_time_base"), Path::new(&time_base),
        ]);
        if let Some(duration) = &final_duration {
            ffmpeg.extend([Path::new("-bf"), Path::new("0"), Path::new("-bsf:v"), Path::new(duration)]);
        }
    }
    ffmpeg.push(out);
    media_tools::ffmpeg(ffmpeg)?;
    ensure!(media_tools::source_stamp(source) == Some(stamp), "source changed while making its matte");
    Ok(report)
}

fn still_matte(args: crate::agent_cli::MatteArgs, source: &Path, width: u32, height: u32, project_delivery: bool) -> Result<Value> {
    use plastic_media::matte::{MatteMode, make_still_matte_with_subject};
    use sha2::{Digest, Sha256};

    ensure!(args.from.unwrap_or_default() == 0.0 && args.to.is_none(), "still images do not have a time range");
    let source = source.canonicalize().context("resolve still matte source")?;
    let stamp = media_tools::source_stamp(&source).context("matte source is not a file")?;
    let mode = MatteMode { fast: args.fast, occlusion: args.occlusion };
    let subject = args.subject.into_matte_subject();
    let root = crate::repo_root();
    let mut key = Sha256::new();
    let lighter_still = mode.fast && !mode.occlusion;
    let cache_version = if lighter_still { "image-png-fast-v2" } else { "image-png-v1" };
    key.update(serde_json::to_vec(&(cache_version, &source, stamp, mode, subject))?);
    key.update(fs::read(root.join("tools/matte/matte.swift")).context("read matte helper source")?);
    let key = hex::encode(key.finalize());
    let deliver = |out: Option<PathBuf>| {
        if let Some(out) = &out {
            ensure!(out.extension().is_some_and(|e| e == "png"), "use the same extension as matte.png");
        }
        let cache = media_tools::state_dir(&args.project, "image-mattes", true)?
            .context("missing image matte cache directory")?;
        let lock = File::options().write(true).create(true).truncate(false).open(cache.join(format!("{key}.lock")))
            .context("open still matte cache lock")?;
        lock.lock().context("lock still matte cache")?;
        let mask = cache.join(format!("{key}.png"));
        let report_path = cache.join(format!("{key}.json"));
        let old = (!args.force).then(|| read_matte_cache(&mask, &report_path)).flatten();
        let reused = old.is_some();
        let mut report = if let Some(report) = old {
            report
        } else {
            let scale = 1.0_f64.min(1920.0 / f64::from(width)).min(1080.0 / f64::from(height));
            let width = ((f64::from(width) * scale).round() as u32).max(1);
            let height = ((f64::from(height) * scale).round() as u32).max(1);
            let analysis_scale = if lighter_still {
                1.0_f64.min(640.0 / f64::from(width.max(height)))
            } else {
                1.0
            };
            let analysis_w = ((f64::from(width) * analysis_scale).round() as u32).max(1);
            let analysis_h = ((f64::from(height) * analysis_scale).round() as u32).max(1);
            let stage = TempDir::new_in(&cache).context("stage still matte cache")?;
            let clip = stage.0.join("source.mov");
            let filter = format!("scale={analysis_w}:{analysis_h},format=yuv444p,pad=ceil(iw/2)*2:ceil(ih/2)*2,setsar=1");
            media_tools::ffmpeg([
                Path::new("-v"), Path::new("error"),
                Path::new("-i"), &source, Path::new("-vf"), Path::new(&filter),
                Path::new("-frames:v"), Path::new("1"), Path::new("-an"), Path::new("-c:v"),
                Path::new("libx264"), Path::new("-pix_fmt"), Path::new("yuv420p"),
                Path::new("-threads"), Path::new("1"), &clip,
            ])?;
            let lossless = stage.0.join("mask.mkv");
            let made = make_still_matte_with_subject(&root, &clip, &lossless, &Default::default(), mode, subject)?;
            let png = stage.0.join("mask.png");
            let mut crop = format!("scale=in_range=tv:out_range=pc,format=gray,crop={analysis_w}:{analysis_h}:0:0");
            if (analysis_w, analysis_h) != (width, height) {
                crop.push_str(&format!(",scale={width}:{height}"));
            }
            media_tools::ffmpeg([
                Path::new("-v"), Path::new("error"), Path::new("-i"), &lossless,
                Path::new("-vf"), Path::new(&crop), Path::new("-frames:v"), Path::new("1"),
                Path::new("-update"), Path::new("1"), &png,
            ])?;
            ensure!(media_tools::source_stamp(&source) == Some(stamp), "source changed while making its matte");
            let mut report = json!({
                "source": source, "first": made.first, "frames": made.frames, "cutout": false,
                "fast": args.fast, "occlusion": args.occlusion,
                "subjectShare": made.subject_frames.map(|n| n as f64 / made.frames as f64)
            });
            if args.subject == crate::agent_cli::SubjectKind::Object {
                report["subject"] = json!(args.subject.as_str());
            }
            if lighter_still {
                report["analysisSize"] = json!({"width": analysis_w, "height": analysis_h});
            }
            publish_matte_cache(&png, &mask, &report_path, &report)?;
            report
        };
        ensure!(media_tools::source_stamp(&source) == Some(stamp), "source changed while making its matte");
        if let Some(out) = out {
            std::io::copy(&mut File::open(&mask)?, &mut File::create_new(&out)?).context("copy cached still matte")?;
        } else {
            report["out"] = json!(mask);
        }
        report["cached"] = json!(reused);
        Ok(report)
    };
    if project_delivery {
        deliver(None)
    } else {
        with_matte_output(args.out, "matte.png", &source, Some(&args.project), |out| deliver(Some(out)))
    }
}

pub fn format_list(report: &Value) -> String {
    let clean = |value: &str| value.chars().map(|c| if c.is_control() { ' ' } else { c }).collect::<String>();
    let cell = |value: &Value| clean(value.as_str().unwrap_or("-"));
    let mut rows = vec![["ID", "NAME", "TYPE", "FILE", "PROXY", "TRANSCRIPT", "ITEMS", "PATH"].map(str::to_owned)];
    for entry in report["media"].as_array().into_iter().flatten() {
        let transcript = match entry["transcript"]["state"].as_str() {
            Some("ready") => match entry["transcript"]["language"].as_str() {
                Some(language) => format!("✓ {}", clean(language)),
                None => "✓".to_owned(),
            },
            Some("pending") => "pending".to_owned(),
            _ => "-".to_owned(),
        };
        let file = if entry["exists"] == true { "present" } else { "missing" };
        let proxy = match entry["proxy_status"]["state"].as_str() {
            Some("ready") => format!("{}p", entry["proxy_status"]["resolution"]),
            Some("not_video" | "none" | "missing_source") | None => "-".to_owned(),
            Some(status) => status.to_owned(),
        };
        rows.push([
            cell(&entry["id"]), cell(&entry["name"]), cell(&entry["kind"]["type"]),
            file.into(), proxy, transcript, entry["items"].to_string(), cell(&entry["path"]),
        ]);
    }
    let widths: [usize; 7] = std::array::from_fn(|i| {
        rows.iter().map(|row| row[i].chars().count()).max().unwrap_or_default()
    });
    let mut out = String::new();
    for row in rows {
        for (cell, width) in row.iter().zip(widths) {
            out.push_str(cell);
            out.extend(std::iter::repeat_n(' ', width - cell.chars().count() + 2));
        }
        out.push_str(&row[widths.len()]);
        out.push('\n');
    }
    out
}

pub fn transcribed_sources(project: &std::path::Path) -> anyhow::Result<std::collections::BTreeSet<String>> {
    let words = plastic_core::history::read_sidecar(project, "transcript.json")?
        .map(|bytes| crate::parse_transcript(&bytes))
        .transpose()?
        .unwrap_or_default();
    Ok(words.into_iter().filter_map(|word| word.media.zip(word.src).map(|(id, _)| id)).collect())
}

pub fn transcript_status(
    project: &std::path::Path,
    id: &str,
    media: &plastic_core::model::Media,
    transcribed: &Result<std::collections::BTreeSet<String>>,
) -> serde_json::Value {
    use crate::agent_audio::{CachedLanguage, cached_language, transcript_active};

    if !matches!(media.kind, MediaKind::Audio { .. } | MediaKind::Video { has_audio: true, .. }) {
        return json!({ "state": "not_applicable", "language": null });
    }
    if transcript_active(project, id) {
        return json!({ "state": "pending", "language": null });
    }
    let transcribed = match transcribed {
        Ok(transcribed) => transcribed,
        Err(error) => return json!({ "state": "unavailable", "language": null, "error": format!("{error:#}") }),
    };
    let source = project.join(&media.path);
    if !transcribed.contains(id) || !source.is_file() {
        return json!({ "state": "missing", "language": null });
    }
    match cached_language(project, id, &source) {
        Ok(CachedLanguage::Ready(language)) => json!({ "state": "ready", "language": language }),
        // Imported words may still be usable in the edit, but without a
        // recognition identity they can't attest to the current source.
        Ok(CachedLanguage::Stale) | Err(_) => json!({ "state": "missing", "language": null }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measure_pixels_finds_the_bright_box_and_colours() {
        // 8x6 black frame with a 3x2 red-ish block at (2,1).
        let mut rgba = [0, 0, 0, 255].repeat(48);
        for y in 1..3 { for x in 2..5 { rgba[(y * 8 + x) * 4..][..4].copy_from_slice(&[200, 100, 50, 255]); } }
        let r = measure_pixels(&rgba, (8, 6), None, 24, &[(3, 2), (0, 0)]).unwrap();
        assert_eq!(r["bounds"], json!({ "x": 2, "y": 1, "width": 3, "height": 2 }));
        assert_eq!(r["points"][0]["color"], "#c86432");
        assert_eq!(r["points"][1]["color"], "#000000");
        let inside = measure_pixels(&rgba, (8, 6), Some([2, 1, 3, 2]), 24, &[]).unwrap();
        assert_eq!(inside["mean_color"], "#c86432");
        assert!(measure_pixels(&rgba, (8, 6), None, 250, &[]).unwrap()["bounds"].is_null());
        assert_eq!(parse_points("1,2; 3,4").unwrap(), vec![(1, 2), (3, 4)]);
        assert!(parse_box(&[5, 3, 4, 3], (8, 6)).is_err());
        assert!(parse_box(&[u32::MAX, 0, 1, 1], (u32::MAX, 1)).is_err());
        assert!(measure_pixels(&[], (0, 0), None, 24, &[]).is_err());
        assert!(measure_pixels(&rgba[..4], (8, 6), None, 24, &[]).is_err());
        assert!(measure_pixels(&rgba, (8, 6), Some([u32::MAX, 0, 1, 1]), 24, &[]).is_err());
        assert!(measure_pixels(&rgba, (8, 6), Some([0, 0, 0, 1]), 24, &[]).is_err());
        let temp = TempDir::new().unwrap();
        let png = temp.0.join("m.png");
        crate::write_png(&png, 8, 6, &rgba).unwrap();
        let r = measure(&png, 0.0, &[], 24, Some("3,2")).unwrap();
        assert_eq!(r["bounds"], json!({ "x": 2, "y": 1, "width": 3, "height": 2 }));
        assert_eq!(r["points"][0]["color"], "#c86432");
        assert!(measure(&png, 0.0, &[], 24, Some("8,0")).is_err());
    }

    #[test]
    fn matte_output_rejects_protected_directories_without_creating_them() {
        let temp = TempDir::new().unwrap();
        let source = temp.0.join("source.png");
        fs::write(&source, b"source").unwrap();

        let plastic_lib = temp.0.join("plastic-library");
        fs::create_dir_all(&plastic_lib).unwrap();
        let lib_injected = plastic_lib.join("injected");
        let err = with_matte_output_in(
            Some(lib_injected.join("cutout.png")),
            "cutout.png",
            &source,
            &plastic_lib,
            None,
            |_| panic!("render must not run for Plastic library path"),
        ).unwrap_err();
        assert!(format!("{err:#}").contains("Plastic library"), "{err:#}");
        assert!(!lib_injected.exists(), "must not create directory inside Plastic library");

        let [ref_parent, ref_name] = plastic_core::format_ids::LIBRARY_DIR;
        let ref_injected = temp.0.join(ref_parent).join(ref_name).join("injected");
        let err = with_matte_output(
            Some(ref_injected.join("cutout.png")),
            "cutout.png",
            &source,
            None,
            |_| panic!("render must not run for reference editor library path"),
        ).unwrap_err();
        assert!(format!("{err:#}").contains("reference editor"), "{err:#}");
        assert!(!ref_injected.exists(), "must not create directory inside reference editor library");

        let cache_injected = temp.0.join("demo.plastic/.plastic/matte-media/injected");
        let err = with_matte_output(
            Some(cache_injected.join("cutout.png")),
            "cutout.png",
            &source,
            None,
            |_| panic!("render must not run for matte cache path"),
        ).unwrap_err();
        assert!(format!("{err:#}").contains("cache file"), "{err:#}");
        assert!(!cache_injected.exists(), "must not create directory inside matte cache");

        let traversal = temp.0.join("missing/../cutout.png");
        assert!(check_matte_output(&traversal, Some(&source), None).is_err());
    }

    #[test]
    fn matte_output_allows_the_given_project_folder_but_not_its_state_or_siblings() {
        let temp = TempDir::new().unwrap();
        let source = temp.0.join("source.png");
        fs::write(&source, b"source").unwrap();
        let lib = temp.0.join("library");
        let project = lib.join("a.plastic");
        let other = lib.join("b.plastic");
        fs::create_dir_all(&project).unwrap();
        fs::create_dir_all(&other).unwrap();
        fs::write(project.join("project.json"), b"{}").unwrap();
        fs::write(other.join("project.json"), b"{}").unwrap();
        let ok = |out: &Path, project: &Path| check_matte_output_in(out, Some(&source), &lib, Some(project));
        ok(&project.join("build/cut.png"), &project).unwrap();
        ok(&project.join("media/cut.png"), &project).unwrap();
        ok(&project.join("cut.png"), &project).unwrap();
        assert!(ok(&other.join("build/cut.png"), &project).is_err(), "another project stays protected");
        assert!(ok(&lib.join("cut.png"), &project).is_err(), "library root stays protected");
        assert!(ok(&other.join("build/cut.png"), &lib).is_err(), "library root cannot masquerade as project");
        assert!(ok(&lib.join("cut.png"), &lib).is_err(), "library root cannot write into itself");

        let [ref_parent, ref_name] = plastic_core::format_ids::LIBRARY_DIR;
        let ref_project = temp.0.join(ref_parent).join(ref_name).join("demo.cardboard");
        fs::create_dir_all(&ref_project).unwrap();
        fs::write(ref_project.join("project.json"), b"{}").unwrap();
        assert!(ok(&ref_project.join("cut.png"), &ref_project).is_err(), "reference editor library stays protected");

        assert!(ok(&project.join(".plastic/matte-media/x.png"), &project).is_err());
        assert!(ok(&project.join(".PLASTIC/x.png"), &project).is_err());
        assert!(ok(&project.join(".plastic"), &project).is_err());
        assert!(ok(&project.join("project.json"), &project).is_err());
        assert!(ok(&project.join("PROJECT.JSON"), &project).is_err());
        assert!(ok(&project.join("timeline.tsx"), &project).is_err());
        assert!(ok(&project.join("transcript.json"), &project).is_err());
        assert!(ok(&project.join(".project-transaction.json"), &project).is_err());

        let nested = project.join("nested.plastic");
        fs::create_dir_all(&nested).unwrap();
        fs::write(nested.join("project.json"), b"{}").unwrap();
        assert!(ok(&nested.join("cut.png"), &project).is_err(), "nested project stays protected");

        fs::write(lib.join("project.json"), b"{}").unwrap();
        assert!(ok(&other.join("build/cut.png"), &lib).is_err(), "planted project.json in library must not bypass guard");
        assert!(ok(&lib.join("cut.png"), &lib).is_err(), "planted project.json in library must not allow root write");
    }

    #[test]
    fn matte_output_accepts_and_creates_safe_nested_path() {
        let temp = TempDir::new().unwrap();
        let source = temp.0.join("source.png");
        fs::write(&source, b"source").unwrap();
        let out = temp.0.join("new/sub/matte.mp4");

        check_matte_output(&out, Some(&source), None).unwrap();
        assert!(!temp.0.join("new").exists(), "check_matte_output must not create directories");

        let report = with_matte_output(Some(out.clone()), "matte.mp4", &source, None, |staged| {
            fs::write(&staged, b"matte-bytes")?;
            Ok(json!({ "ok": true }))
        }).unwrap();
        assert_eq!(report["out"], json!(out));
        assert_eq!(fs::read(&out).unwrap(), b"matte-bytes");
    }

    #[test]
    fn media_inspect_grab_reads_a_large_jpeg_still() {
        let scratch = TempDir::new().unwrap();
        let still = scratch.0.join("photo.jpg");
        media_tools::ffmpeg([
            "-f", "lavfi", "-i", "color=red:s=1880x1296:d=1",
            "-frames:v", "1", "-y", still.to_str().unwrap(),
        ]).unwrap();
        let out = scratch.0.join("out.png");
        let report = grab(&still, Some(out.clone()), GrabOptions { width: Some(320), ..Default::default() }).unwrap();
        assert_eq!(report["width"], 320);
        assert!(out.is_file());
    }

    #[test]
    fn grab_creates_missing_parent_directories() {
        let temp = TempDir::new().unwrap();
        let clip = temp.0.join("clip.mp4");
        media_tools::ffmpeg([
            Path::new("-v"), Path::new("error"),
            Path::new("-f"), Path::new("lavfi"),
            Path::new("-i"), Path::new("color=c=red:s=64x64:r=10:d=1"),
            Path::new("-c:v"), Path::new("libx264"),
            Path::new("-pix_fmt"), Path::new("yuv420p"),
            Path::new("-y"), &clip,
        ]).unwrap();

        let out = temp.0.join("new/sub/frame.png");
        let report = grab(&clip, Some(out.clone()), GrabOptions::default()).unwrap();
        assert_eq!(report["out"], json!(out));
        assert_eq!(report["width"], 64);
        assert_eq!(report["height"], 64);
        assert!(fs::read(&out).unwrap().starts_with(b"\x89PNG\r\n\x1a\n"));
    }

    #[test]
    fn measure_reports_snapped_video_timestamp_matching_grab() {
        let temp = TempDir::new().unwrap();
        let clip = temp.0.join("clip.mp4");
        media_tools::ffmpeg([
            Path::new("-v"), Path::new("error"),
            Path::new("-f"), Path::new("lavfi"),
            Path::new("-i"), Path::new("color=c=red:s=64x64:r=24:d=1"),
            Path::new("-c:v"), Path::new("libx264"),
            Path::new("-pix_fmt"), Path::new("yuv420p"),
            Path::new("-y"), &clip,
        ]).unwrap();

        let grabbed = grab(
            &clip,
            Some(temp.0.join("frame.png")),
            GrabOptions { at: Some(0.52), ..Default::default() },
        ).unwrap();
        let measured = measure(&clip, 0.52, &[], 24, None).unwrap();
        assert_eq!(grabbed["at"], json!(0.5));
        assert_eq!(measured["at"], grabbed["at"]);
    }

    #[test]
    fn measure_and_levels_handle_single_frame_long_delay_gif() {
        let temp = TempDir::new().unwrap();
        let gif = temp.0.join("still.gif");
        media_tools::ffmpeg([
            Path::new("-v"), Path::new("error"),
            Path::new("-f"), Path::new("lavfi"),
            Path::new("-i"), Path::new("color=c=red:s=64x64:r=0.2"),
            Path::new("-frames:v"), Path::new("1"),
            Path::new("-y"), &gif,
        ]).unwrap();

        let measured = measure(&gif, 2.5, &[], 24, None).unwrap();
        assert_eq!(measured["at"], json!(0.0));
        let luma = levels(&gif, None).unwrap();
        assert_eq!(luma["at"], json!(0.0));
    }

    #[test]
    fn sheet_tiles_a_still_jpeg_photo() {
        let scratch = TempDir::new().unwrap();
        let root = scratch.0.join("sheet.plastic");
        crate::agent_cli::project(crate::agent_cli::ProjectCmd::Create {
            name: "Sheet still test".into(),
            out: Some(root.clone()),
            open: false,
            focus: false,
            width: None, height: None, fps: None,
        }).unwrap();
        let photo = scratch.0.join("photo.jpg");
        media_tools::ffmpeg([
            "-v", "error", "-f", "lavfi", "-i", "testsrc2=s=160x120",
            "-frames:v", "1", "-y", photo.to_str().unwrap(),
        ]).unwrap();
        let probed = probe::probe(&photo).unwrap();
        assert_eq!(probed.kind, probe::ProbeKind::Image);
        assert!(probed.duration > 0.0);
        crate::add_media_cmd(&root, &photo, Some("photo".into()), None, 0.0, 1.0).unwrap();
        let out = scratch.0.join("sheet.png");
        let report = sheet(&root, &[], false, 4, 160, &out).unwrap();
        assert_eq!(report["out"], json!(out));
        assert_eq!(report["media"], json!(["photo.jpg"]));
        assert_eq!(report["columns"], 1);
        assert_eq!(report["rows"], 1);
        assert!(fs::read(&out).unwrap().starts_with(b"\x89PNG\r\n\x1a\n"));
    }
}

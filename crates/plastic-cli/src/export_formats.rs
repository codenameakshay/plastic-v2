use crate::{Project, agent_cli, library};
use anyhow::{Context, Result, bail, ensure};
use plastic_core::time::Time;
use plastic_render::export::{
    ExtraVideo, GIF_PALETTES, GIF_RATES, GifDither, GifOptions, RasterFormat, RasterOptions,
    TimelineFormat, export_raster_with_features, export_timeline_checked, require_no_placeholders,
};
use serde_json::{Value, json};
use std::io::Write;
use std::path::{Path, PathBuf};

/// Export a project to video, GIF, or an editable timeline.
///
/// Fast segmented export (default for H.264 video):
///   - Overlaps audio mixing/LUFS mastering/AAC encoding with video rendering.
///   - Deduplicates code graphics via pure-Node VDOM analysis + GPU atlas caching.
///   - Renders and encodes 6-8 GOP-aligned segments in parallel on Metal/x264 with
///     duplicate-frame skipping and resumable segment checkpoints under
///     `$PLASTIC_CODE_CACHE/export_resume/` (reused automatically if interrupted).
///   - Progress events on stderr include `eta_seconds` and `phases`.
///
/// Environment toggles:
///   - `PLASTIC_FAST_EXPORT=0`  Force the legacy single-stream export path.
///   - `PLASTIC_CODE_EXACT=0`   Opt into approximate code: evaluate at project fps, quantize
///     sub-pixel drift and reuse frames. Faster, but moving graphics can drop to 30 fps.
#[derive(clap::Args, Clone)]
pub(super) struct Args {
    #[arg(value_parser = library::resolve_project)]
    pub(super) project: PathBuf,
    pub(super) out: PathBuf,
    #[arg(long, value_parser = ["480p", "720p", "1080p", "4k"], conflicts_with = "size")]
    pub(super) res: Option<String>,
    #[arg(long)]
    pub(super) size: Option<String>,
    #[arg(long)]
    pub(super) fps: Option<u32>,
    #[arg(long, value_parser = ["mp4", "webm", "mov", "mkv", "gif", "fcpxml", "premiere", "xml", "edl", "otio"])]
    pub(super) format: Option<String>,
    /// Video codec: auto, h264, hevc, pro_res, av1, or vp9.
    #[arg(long)]
    pub(super) codec: Option<String>,
    #[arg(long)]
    pub(super) from: Option<f64>,
    #[arg(long)]
    pub(super) to: Option<f64>,
    #[arg(long, value_parser = ["very low", "low", "medium", "high", "very high"], conflicts_with = "bitrate")]
    pub(super) quality: Option<String>,
    #[arg(long, value_parser = agent_cli::parse_mbps)]
    pub(super) bitrate: Option<u32>,
    /// Normalize export loudness to an integrated LUFS target.
    #[arg(long, allow_hyphen_values = true)]
    pub(super) target_lufs: Option<f64>,
    /// Limit export true peak to this dBTP ceiling; enables the limiter.
    #[arg(long, allow_hyphen_values = true)]
    pub(super) limiter_ceiling_dbtp: Option<f64>,
    /// Code-graphics renderer worker count (scales the multi-page headless-shell atlas pool while respecting memory bounds).
    #[arg(long, default_value_t = 4)]
    pub(super) code_workers: usize,
    #[arg(long)]
    pub(super) no_mattes: bool,
    /// Start a detached video export and print its job ID.
    #[arg(long)]
    pub(super) no_wait: bool,
    /// Copy source files next to an editable timeline.
    #[arg(long)]
    pub(super) include_media: bool,
    /// GIF palette limit: 64, 128, or 256.
    #[arg(long)]
    pub(super) colors: Option<u32>,
    /// GIF dithering: none, floyd-steinberg, or atkinson.
    #[arg(long, value_parser = ["none", "floyd-steinberg", "atkinson"])]
    pub(super) dither: Option<String>,
    /// Draw a Plastic watermark on the exported frames.
    #[arg(long)]
    pub(super) watermark: bool,
    /// Write a sibling SRT file from the edited visible caption track.
    #[arg(long)]
    pub(super) srt: bool,
    #[arg(skip)]
    pub(super) srt_out: Option<PathBuf>,
    #[arg(skip)]
    pub(super) vtt_out: Option<PathBuf>,
    /// Export a clean picture without burning timeline captions into the video.
    #[arg(long)]
    pub(super) clean: bool,
    #[command(flatten)]
    pub(super) delivery: crate::delivery_cmd::DeliveryArgs,
}

pub(super) fn ensure_destinations_do_not_alias_sources(
    project: &Project,
    project_dir: &Path,
    additional_sources: &[PathBuf],
    destinations: &[&Path],
) -> Result<()> {
    for destination in destinations {
        ensure!(!destination.is_dir(), "export destination is a directory: {}", destination.display());
        plastic_render::export::ensure_output_does_not_replace_sources(project, project_dir, destination, additional_sources)?;
    }
    Ok(())
}

pub(super) fn ensure_destinations_are_distinct(destinations: &[&Path]) -> Result<()> {
    let identity = |destination: &Path| {
        destination.canonicalize().unwrap_or_else(|_| {
            let parent = destination.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
            parent.canonicalize().unwrap_or_else(|_| parent.to_owned()).join(destination.file_name().unwrap_or_default())
        })
    };
    for (index, destination) in destinations.iter().enumerate() {
        let current = identity(destination);
        for other in &destinations[..index] {
            let previous = identity(other);
            let aliases = if cfg!(target_os = "macos") {
                current.to_string_lossy().to_lowercase() == previous.to_string_lossy().to_lowercase()
            } else {
                current == previous
            };
            ensure!(!aliases, "delivery destinations alias each other: {} and {}", other.display(), destination.display());
        }
    }
    Ok(())
}

pub(super) fn write_srt(
    path: &Path,
    text: &str,
    before_publish: impl FnOnce() -> Result<()>,
) -> Result<()> {
    let parent = path.parent().filter(|parent| !parent.as_os_str().is_empty()).unwrap_or(Path::new("."));
    std::fs::create_dir_all(parent)?;
    let name = path.file_name().context("SRT destination has no file name")?.to_string_lossy();
    let temp = parent.join(format!(".{name}.{}.{}.tmp", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_nanos()));
    let result = (|| {
        let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(&temp)
            .with_context(|| format!("create staged SRT {}", temp.display()))?;
        file.write_all(text.as_bytes()).with_context(|| format!("write staged SRT {}", temp.display()))?;
        file.sync_all().with_context(|| format!("sync staged SRT {}", temp.display()))?;
        before_publish()?;
        std::fs::rename(&temp, path).with_context(|| format!("publish SRT {}", path.display()))
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    result
}

pub(super) struct StagedOutput {
    destination: PathBuf,
    staged: PathBuf,
}

fn mux_soft_subtitle(video: &Path, captions: &Path, output: &Path) -> Result<()> {
    let result = std::process::Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-y", "-i"])
        .arg(video)
        .arg("-i")
        .arg(captions)
        .args(["-map", "0", "-map", "1:0", "-c", "copy", "-c:s", "mov_text"])
        .arg(output)
        .output()
        .context("start soft-subtitle mux")?;
    ensure!(result.status.success(), "soft-subtitle mux failed: {}", String::from_utf8_lossy(&result.stderr).trim());
    Ok(())
}

impl StagedOutput {
    pub(super) fn new(destination: &Path) -> Result<Self> {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let parent = destination.parent().filter(|parent| !parent.as_os_str().is_empty()).unwrap_or(Path::new("."));
        let stem = destination.file_stem().context("export destination has no file name")?.to_string_lossy();
        let extension = destination.extension().map(|ext| ext.to_string_lossy());
        let staged = loop {
            let suffix = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let name = match &extension {
                Some(ext) => format!(".{stem}.plastic-{}-{suffix}.{ext}", std::process::id()),
                None => format!(".{stem}.plastic-{}-{suffix}", std::process::id()),
            };
            let candidate = parent.join(name);
            if candidate.symlink_metadata().is_err() { break candidate; }
        };
        Ok(Self { destination: destination.to_owned(), staged })
    }

    pub(super) fn path(&self) -> &Path { &self.staged }

    pub(super) fn publish(self, check: impl FnOnce() -> Result<()>) -> Result<()> {
        check()?;
        std::fs::rename(&self.staged, &self.destination)
            .with_context(|| format!("publish export {}", self.destination.display()))?;
        Ok(())
    }
}

impl Drop for StagedOutput {
    fn drop(&mut self) { let _ = std::fs::remove_file(&self.staged); }
}

enum Mode {
    Legacy,
    Timeline(TimelineFormat, bool),
    Raster(RasterOptions),
}

struct Plan {
    base: agent_cli::ExportArgs,
    mode: Mode,
    delivery: crate::delivery_cmd::DeliveryArgs,
    vtt_out: Option<PathBuf>,
}

fn plan(a: Args, cli: bool) -> Result<Plan> {
    ensure!(
        a.res.is_none() || a.size.is_none(),
        "give either resolution or size"
    );
    ensure!(
        a.quality.is_none() || a.bitrate.is_none(),
        "give either quality or bitrate"
    );
    ensure!(a.target_lufs.is_none_or(|n| n.is_finite() && (-36.0..=0.0).contains(&n)),
        "target loudness must be between -36 and 0 LUFS");
    ensure!(a.limiter_ceiling_dbtp.is_none_or(|n| n.is_finite() && (-20.0..=0.0).contains(&n)),
        "limiter ceiling must be between -20 and 0 dBTP");
    let codec = a
        .codec
        .as_deref()
        .map(|s| s.to_ascii_lowercase().replace('-', "_"));
    let ext = a
        .out
        .extension()
        .and_then(|s| s.to_str())
        .map(str::to_ascii_lowercase);
    let format = a
        .format
        .as_deref()
        .or(ext.as_deref())
        .unwrap_or(match codec.as_deref() {
            Some("h264_mov" | "pro_res" | "prores") => "mov",
            Some("h264_mkv") => "mkv",
            Some("vp9") => "webm",
            _ => "mp4",
        });
    let format = if format == "premiere" { "xml" } else { format };
    ensure!(
        matches!(
            format,
            "mp4" | "mov" | "mkv" | "webm" | "gif" | "fcpxml" | "xml" | "edl" | "otio"
        ),
        "unsupported output format {format}"
    );
    ensure!(
        ext.as_deref().is_none_or(|ext| ext == format),
        "--format {format} needs an output path ending in .{format}"
    );
    let mut out = a.out;
    if ext.is_none() {
        out.set_extension(format);
    }
    let mut base = agent_cli::ExportArgs {
        project: a.project,
        out,
        res: a.res,
        size: a.size,
        fps: a.fps,
        format: Some(format.into()),
        codec: None,
        from: a.from,
        to: a.to,
        quality: a.quality,
        bitrate: a.bitrate,
        target_lufs: a.target_lufs,
        limiter_ceiling_dbtp: a.limiter_ceiling_dbtp,
        srt: a.srt,
        srt_out: a.srt_out,
        clean: a.clean,
        code_workers: a.code_workers,
        no_mattes: a.no_mattes,
        no_wait: a.no_wait,
    };

    ensure!(!a.delivery.subtitle_track || matches!(format, "mp4" | "mov"), "--subtitle-track requires an MP4 or MOV output");
    if a.delivery.alpha {
        ensure!(format == "mov", "--alpha writes ProRes 4444 and needs a .mov output");
        ensure!(codec.as_deref().is_none_or(|codec| matches!(codec, "prores" | "pro_res" | "prores_4444" | "pro_res_4444" | "prores4444")),
            "--alpha always writes ProRes 4444; drop --codec");
        ensure!(base.quality.is_none() && base.bitrate.is_none(), "ProRes 4444 has no quality or bitrate setting");
    }
    let codec = codec.filter(|_| !a.delivery.alpha);
    let mode = if matches!(format, "fcpxml" | "xml" | "edl" | "otio") {
        ensure!(
            base.res.is_none()
                && base.size.is_none()
                && codec.is_none()
                && base.from.is_none()
                && base.to.is_none()
                && base.quality.is_none()
                && base.bitrate.is_none()
                && a.target_lufs.is_none()
                && a.limiter_ceiling_dbtp.is_none()
                && !a.srt
                && !a.clean
                && !a.delivery.vtt && !a.delivery.subtitle_track
                && !a.delivery.overlays() && !a.delivery.alpha
                && !base.no_mattes
                && a.colors.is_none()
                && a.dither.is_none()
                && !a.watermark,
            "editable timeline export accepts only --fps and --include-media"
        );
        ensure!(
            cli || !a.include_media,
            "use the CLI for an editable timeline with copied media"
        );
        Mode::Timeline(
            match format {
                "fcpxml" => TimelineFormat::Fcpxml,
                "edl" => TimelineFormat::Edl,
                "otio" => TimelineFormat::Otio,
                _ => TimelineFormat::Premiere,
            },
            a.include_media,
        )
    } else if format == "gif" {
        ensure!(
            codec.is_none() && base.quality.is_none() && base.bitrate.is_none() && !a.include_media
                && a.target_lufs.is_none() && a.limiter_ceiling_dbtp.is_none() && !a.srt && !a.clean && !a.delivery.vtt && !a.delivery.subtitle_track && !a.delivery.alpha,
            "GIF export uses palette and dithering instead of video codec and quality"
        );
        ensure!(
            base.res
                .as_deref()
                .is_none_or(|r| matches!(r, "480p" | "720p")),
            "GIF resolution preset must be 480p or 720p"
        );
        if base.size.is_none() && base.res.is_none() {
            base.res = Some("480p".into());
        }
        let colors = a.colors.unwrap_or(256);
        ensure!(
            GIF_PALETTES.contains(&colors),
            "GIF palette must have 64, 128, or 256 colors"
        );
        let dither = match a.dither.as_deref() {
            Some("none") => GifDither::None,
            None | Some("floyd-steinberg") => GifDither::FloydSteinberg,
            Some("atkinson") => GifDither::Atkinson,
            Some(other) => bail!("unknown GIF dithering {other}"),
        };
        let fps = base.fps.unwrap_or(10);
        ensure!(
            GIF_RATES.contains(&fps),
            "GIF frame rate must be 5, 10, 15, 20, or 30"
        );
        base.fps = Some(fps);
        Mode::Raster(RasterOptions {
            format: RasterFormat::Gif(GifOptions {
                colors,
                dither,
                phase: Time::ZERO,
            }),
            watermark: a.watermark,
        })
    } else {
        ensure!(
            !a.include_media && a.colors.is_none() && a.dither.is_none(),
            "use --include-media for timelines and --colors or --dither for GIF"
        );
        let (native, extra) = video_codec(format, codec.as_deref())?;
        base.codec = native.map(str::to_owned);
        if cli {
            crate::export_defaults(&mut base)?;
        }
        if a.watermark || extra.is_some() {
            Mode::Raster(RasterOptions {
                format: extra.map_or(RasterFormat::Video, RasterFormat::ExtraVideo),
                watermark: a.watermark,
            })
        } else {
            Mode::Legacy
        }
    };
    if base.res.as_deref() == Some("480p") && matches!(mode, Mode::Legacy) {
        let size = output_size(&Project::load(&base.project)?, &base)?
            .context("missing 480p resolution")?;
        base.res = None;
        base.size = Some(format!("{}x{}", size.0, size.1));
    }
    let mode = if a.delivery.any() && matches!(mode, Mode::Legacy) { Mode::Raster(RasterOptions::default()) } else { mode };
    if let Some(plastic_render::export::Timecode([.., frame])) = a.delivery.timecode()? {
        let fps = match base.fps {
            Some(fps) => fps,
            None => Project::load(&base.project)?.canvas.fps,
        };
        ensure!(frame < fps, "timecode start frame {frame} must be below the {fps} fps frame rate for {}", base.out.display());
    }
    ensure!(
        !base.no_wait || matches!(mode, Mode::Legacy),
        "--no-wait is only available for standard unwatermarked video exports"
    );
    Ok(Plan { base, mode, delivery: a.delivery, vtt_out: a.vtt_out })
}

fn video_codec(
    format: &str,
    codec: Option<&str>,
) -> Result<(Option<&'static str>, Option<ExtraVideo>)> {
    use ExtraVideo::*;
    let native = match (format, codec) {
        (_, None | Some("auto")) => None,
        ("mp4", Some("h264" | "avc" | "h.264")) => Some("h264"),
        ("mov", Some("h264" | "avc" | "h.264" | "h264_mov")) => Some("h264_mov"),
        ("mkv", Some("h264" | "avc" | "h.264" | "h264_mkv")) => Some("h264_mkv"),
        ("mp4", Some("hevc" | "h265" | "h.265")) => Some("hevc"),
        ("mov", Some("prores" | "pro_res")) => Some("pro_res"),
        ("webm", Some("vp9")) => Some("vp9"),
        (container, Some(codec)) => {
            let extra = match (container, codec) {
                ("mov", "hevc" | "h265" | "h.265") => HevcMov,
                ("mkv", "hevc" | "h265" | "h.265") => HevcMkv,
                ("mkv", "vp9") => Vp9Mkv,
                ("mkv", "av1") => Av1Mkv,
                ("mp4", "av1") => Av1Mp4,
                ("webm", "av1") => Av1Webm,
                _ => bail!("codec {codec} does not match the .{format} container"),
            };
            return Ok((None, Some(extra)));
        }
    };
    Ok((native, None))
}

fn output_size(p: &Project, a: &agent_cli::ExportArgs) -> Result<Option<(u32, u32)>> {
    if let Some(res) = a.res.as_deref() {
        let short = match res {
            "480p" => 480,
            "720p" => 720,
            "1080p" => 1080,
            "4k" => 2160,
            _ => bail!("unknown resolution {res}"),
        };
        let scale = f64::from(short) / f64::from(p.canvas.width.min(p.canvas.height));
        let even = |n| (f64::from(n) * scale / 2.0).round() as u32 * 2;
        Ok(Some((even(p.canvas.width), even(p.canvas.height))))
    } else {
        a.size.as_deref().map(crate::parse_size).transpose()
    }
}

pub(super) fn run(a: Args) -> Result<Value> {
    run_jobs(a, true)
}

/// `plastic render` with delivery flags: the project size and frame rate, unless a preset sets them.
pub(super) fn render_delivery(a: Args) -> Result<Value> {
    run_jobs(a, false)
}

fn run_jobs(a: Args, cli: bool) -> Result<Value> {
    a.delivery.check()?;
    let plans = preset_jobs(a)?.into_iter().map(|job| plan(job, cli)).collect::<Result<Vec<_>>>()?;
    let destinations: Vec<PathBuf> = plans.iter().flat_map(|plan| {
        let out = &plan.base.out;
        [Some(out.clone()), plan.base.srt.then(|| out.with_extension("srt")), plan.delivery.vtt.then(|| out.with_extension("vtt"))]
    }).flatten().collect();
    let destinations: Vec<&Path> = destinations.iter().map(PathBuf::as_path).collect();
    ensure_destinations_are_distinct(&destinations)?;
    if let [first, _, ..] = &plans[..] {
        let home = std::env::var_os("HOME").map(PathBuf::from).context("HOME is required to protect open-project media during export")?;
        let project = Project::load(&first.base.project)?;
        let sources = plastic_render::delivery::DeliverySources::discover(&home, &first.base.project, &project)?;
        ensure_destinations_do_not_alias_sources(&project, &first.base.project, sources.paths(), &destinations)?;
    }
    let mut reports = plans.into_iter().map(|plan| execute(plan, cli)).collect::<Result<Vec<_>>>()?;
    Ok(if reports.len() == 1 { reports.remove(0) } else { json!({ "exports": reports }) })
}

/// One `Args` per `--preset`, each with the preset's container, size, frame rate, codec and bitrate.
/// One preset writes `out`; several write `<stem>-<preset>.<container>` beside it.
fn preset_jobs(mut a: Args) -> Result<Vec<Args>> {
    use plastic_media::encode::Codec;
    let ids = std::mem::take(&mut a.delivery.presets);
    if ids.is_empty() {
        return Ok(vec![a]);
    }
    ensure!(
        a.res.is_none() && a.size.is_none() && a.fps.is_none() && a.format.is_none() && a.codec.is_none()
            && a.quality.is_none() && a.bitrate.is_none() && !a.delivery.alpha,
        "--preset sets the size, frame rate, codec and bitrate; drop --res, --size, --fps, --format, --codec, --quality, --bitrate and --alpha"
    );
    ensure!(ids.len() == 1 || !a.no_wait, "--no-wait starts one export; give one --preset");
    let canvas = Project::load(&a.project)?.canvas;
    let stem = a.out.file_stem().context("export destination has no file name")?.to_string_lossy().into_owned();
    ids.iter().map(|id| {
        let preset = plastic_render::delivery::preset(id)?;
        let mut job = a.clone();
        job.out = match a.out.extension() {
            _ if ids.len() > 1 => a.out.with_file_name(format!("{stem}-{id}.{}", preset.container)),
            Some(ext) => {
                ensure!(ext.eq_ignore_ascii_case(preset.container), "preset {id} writes .{}; name the output {stem}.{}", preset.container, preset.container);
                a.out.clone()
            }
            None => a.out.with_extension(preset.container),
        };
        let even = |n: f64| (n / 2.0).round() as u32 * 2;
        let (width, height) = match (preset.short_side, preset.aspect) {
            (None, _) => (canvas.width, canvas.height),
            (Some(short), None) => {
                let scale = f64::from(short) / f64::from(canvas.width.min(canvas.height));
                (even(f64::from(canvas.width) * scale), even(f64::from(canvas.height) * scale))
            }
            (Some(short), Some((aw, ah))) => {
                let unit = f64::from(short) / f64::from(aw.min(ah));
                (even(f64::from(aw) * unit), even(f64::from(ah) * unit))
            }
        };
        job.size = Some(format!("{width}x{height}"));
        job.fps = Some(preset.fps.unwrap_or(canvas.fps));
        job.format = Some(preset.container.into());
        job.bitrate = preset.bitrate_mbps;
        job.delivery.alpha = preset.codec == Codec::ProRes4444;
        job.codec = match preset.codec {
            Codec::H264 | Codec::H264Mov | Codec::H264Mkv => Some("h264".into()),
            Codec::Hevc => Some("hevc".into()),
            Codec::ProRes => Some("pro_res".into()),
            Codec::Vp9 => Some("vp9".into()),
            Codec::ProRes4444 => None,
        };
        Ok(job)
    }).collect()
}

fn one_preset(a: Args) -> Result<Args> {
    let mut jobs = preset_jobs(a)?;
    ensure!(jobs.len() == 1, "export_video takes one preset per call; call it once per preset, or use plastic export with several --preset flags");
    Ok(jobs.remove(0))
}

// The existing MCP supervisor owns the project lease and the single-file staging
// directory. Its detached worker accepts only the original video request type.
pub(super) fn mcp_supervisor(a: Args, wait: bool) -> Result<agent_cli::ExportArgs> {
    let Plan { base, mode, delivery, .. } = plan(one_preset(a)?, false)?;
    ensure!(wait || (!base.srt && !delivery.vtt && !delivery.subtitle_track), "caption sidecars and soft subtitle tracks require a synchronous export");
    if base.srt || delivery.vtt {
        let srt = base.out.with_extension("srt");
        let vtt = base.out.with_extension("vtt");
        let mut destinations = vec![base.out.as_path()];
        if base.srt { destinations.push(srt.as_path()); }
        if delivery.vtt { destinations.push(vtt.as_path()); }
        ensure_destinations_are_distinct(&destinations)?;
    }
    ensure!(
        wait || matches!(mode, Mode::Legacy),
        "set noWait: false for this export format"
    );
    Ok(base)
}

pub(super) fn mcp_render(a: Args) -> Result<Value> {
    execute(plan(one_preset(a)?, false)?, false)
}

fn execute(plan: Plan, cli: bool) -> Result<Value> {
    let Plan { base, mode, delivery, vtt_out } = plan;
    if matches!(mode, Mode::Legacy) && !delivery.any() {
        return if cli {
            agent_cli::export(base)
        } else {
            agent_cli::render_export(base)
        };
    }
    let _lease = cli
        .then(|| crate::jobs::claim_project(&base.project))
        .transpose()?;
    match mode {
        Mode::Timeline(format, include_media) => {
            let p = Project::load(&base.project)?;
            let home = std::env::var_os("HOME").map(PathBuf::from).context("HOME is required to protect open-project media during export")?;
            let sources = plastic_render::delivery::DeliverySources::discover(&home, &base.project, &p)?;
            let media_out = include_media.then(|| base.out.with_extension("media"));
            let destinations = || std::iter::once(base.out.as_path()).chain(media_out.as_deref()).collect::<Vec<_>>();
            ensure_destinations_do_not_alias_sources(&p, &base.project, sources.paths(), &destinations())?;
            let result = export_timeline_checked(
                &p,
                &base.project,
                &base.out,
                format,
                base.fps.unwrap_or(p.canvas.fps),
                include_media,
                || {
                    let current_sources = sources.refresh_paths(&p)?;
                    ensure_destinations_do_not_alias_sources(&p, &base.project, &current_sources, &destinations())
                },
            )?;
            Ok(serde_json::to_value(result)?)
        }
        Mode::Raster(raster) => render(base, raster, delivery, vtt_out),
        Mode::Legacy => unreachable!(),
    }
}

fn gif_range(
    p: &Project,
    a: &agent_cli::ExportArgs,
    fps: u32,
) -> Result<(std::ops::Range<u64>, Time)> {
    let from = a
        .from
        .map(crate::checked_seconds)
        .transpose()?
        .unwrap_or(Time::ZERO);
    let to =
        a.to.map(crate::checked_seconds)
            .transpose()?
            .unwrap_or(p.duration())
            .min(p.duration());
    ensure!(to > from, "GIF time range is empty");
    let duration = to - from;
    ensure!(
        duration <= Time::from_millis(30_000),
        "GIF time range cannot exceed 30 seconds"
    );
    let frame = from.frame_ceil(fps);
    let k = frame - u64::from(Time::of_frame(frame, fps) > from);
    let count = plastic_core::plan::frames_before(duration, fps);
    ensure!(count > 0, "GIF time range is empty");
    Ok((
        k..k + count,
        from - Time::of_frame(k, fps),
    ))
}

fn render(a: agent_cli::ExportArgs, mut raster: RasterOptions, delivery: crate::delivery_cmd::DeliveryArgs, requested_vtt_out: Option<PathBuf>) -> Result<Value> {
    use plastic_render::export::ExportOptions;
    let mut diary = crate::RenderDiary::new();
    let result = (|| {
        let is_gif = matches!(raster.format, RasterFormat::Gif(_));
        let home = std::env::var_os("HOME").map(PathBuf::from).context("HOME is required to protect open-project media during export")?;
        let initial_project = Project::load(&a.project)?;
        let srt_out = a.srt.then(|| a.out.with_extension("srt"));
        let vtt_out = delivery.vtt.then(|| requested_vtt_out.clone().unwrap_or_else(|| a.out.with_extension("vtt")));
        let destinations = || std::iter::once(a.out.as_path()).chain(srt_out.as_deref()).chain(vtt_out.as_deref()).collect::<Vec<_>>();
        ensure_destinations_are_distinct(&destinations())?;
        let initial_sources = plastic_render::delivery::DeliverySources::discover(&home, &a.project, &initial_project)?;
        ensure_destinations_do_not_alias_sources(&initial_project, &a.project, initial_sources.paths(), &destinations())?;
        let format = a.format.as_deref().context("missing export format")?;
        let native = a.codec.as_deref().unwrap_or(match format {
            "mov" if a.quality.is_some() => "h264_mov",
            "mov" => "pro_res",
            "mkv" => "h264_mkv",
            "webm" => "vp9",
            _ => "h264",
        });
        let codec = if delivery.alpha { plastic_media::encode::Codec::ProRes4444 } else { crate::parse_codec(native)? };
        ensure!(
            a.quality.is_none() || native != "pro_res",
            "ProRes does not support --quality"
        );
        let bitrate = match (a.bitrate, a.quality.as_deref()) {
            (Some(n), None) if (1..=1000).contains(&n) => n,
            (None, None | Some("high")) => 20,
            (None, Some("very low")) => 2,
            (None, Some("low")) => 5,
            (None, Some("medium")) => 10,
            (None, Some("very high")) => 40,
            _ => bail!("give a quality preset or a bitrate from 1 to 1000 Mbps"),
        };
        let encoder = match raster.format {
            RasterFormat::Gif(_) => "gif",
            RasterFormat::ExtraVideo(codec) => codec.encoder(),
            RasterFormat::Video if delivery.alpha => "prores_ks",
            RasterFormat::Video => match native {
                "pro_res" => "prores_videotoolbox",
                "vp9" => "libvpx-vp9",
                "hevc" => "hevc_videotoolbox",
                _ => plastic_media::encode::h264_encoder(),
            },
        };
        eprintln!("{}", json!({"event": "export.encoder", "encoder": encoder}));
        let mattes = if a.no_mattes {
            Vec::new()
        } else {
            crate::prepare_mattes(&a.project, &|p| {
                require_no_placeholders(p)?;
                if is_gif {
                    gif_range(p, &a, a.fps.context("missing GIF frame rate")?)?;
                    Ok(())
                } else {
                    let (fps, range) = crate::render_range(p, a.from, a.to, a.fps)?;
                    plastic_render::pass::require_valid_shaders(
                        p,
                        fps,
                        std::slice::from_ref(&range),
                    )
                }
            })?
        };
        let mut p = Project::load(&a.project)?;
        let source_project = p.clone();
        let sources = plastic_render::delivery::DeliverySources::discover(&home, &a.project, &source_project)?;
        ensure_destinations_do_not_alias_sources(&source_project, &a.project, sources.paths(), &destinations())?;
        let (fps, range) = if let RasterFormat::Gif(gif) = &mut raster.format {
            let fps = a.fps.context("missing GIF frame rate")?;
            let (range, phase) = gif_range(&p, &a, fps)?;
            gif.phase = phase;
            (fps, range)
        } else {
            crate::render_range(&p, a.from, a.to, a.fps)?
        };
        let srt_text = srt_out.as_ref().map(|_| plastic_render::delivery::caption_srt(
            &p,
            Time::of_frame(range.start, fps)..Time::of_frame(range.end, fps),
        )).transpose()?;
        let vtt_text = (delivery.vtt || delivery.subtitle_track).then(|| plastic_render::delivery::caption_vtt(
            &p,
            Time::of_frame(range.start, fps)..Time::of_frame(range.end, fps),
        )).transpose()?;
        ensure!(!delivery.subtitle_track || vtt_text.as_deref().is_some_and(|text| text.contains("-->")),
            "--subtitle-track needs at least one visible caption in the exported range");
        let joins = if is_gif {
            crate::joins::Report {
                joins: Vec::new(),
                join_check_errors: Default::default(),
            }
        } else {
            let join_range = (a.from.is_some() || a.to.is_some())
                .then(|| range.start as f64 / f64::from(fps)..range.end as f64 / f64::from(fps));
            let report = crate::joins::Scan::new(&p, &a.project).report_in(join_range);
            report.warn();
            report
        };
        if p.tracks.iter().any(|t| t.solo) {
            for track in &mut p.tracks {
                track.muted |= !track.solo;
            }
        }
        let staged = StagedOutput::new(&a.out)?;
        let opts = ExportOptions {
            out: staged.path().to_owned(),
            frames: Some(range),
            bitrate_mbps: bitrate,
            repo_root: crate::repo_root(),
            code_workers: a.code_workers,
            cancel: Default::default(),
            codec,
            size: output_size(&p, &a)?,
            fps: a.fps,
        };
        let render_project = if a.clean { plastic_render::delivery::without_burned_captions(&p) } else { p.clone() };
        let mut last = (String::new(), u64::MAX);
        let mut stage_started = std::time::Instant::now();
        let report = export_raster_with_features(
            &render_project,
            &a.project,
            &opts,
            raster,
            plastic_render::export::ExportFeatures {
                audio: plastic_render::export::AudioExportOptions {
                    target_lufs: a.target_lufs,
                    limiter_ceiling_dbtp: a.limiter_ceiling_dbtp,
                },
                timecode: delivery.timecode()?,
                watermark_image: delivery.watermark_image()?,
            },
            &mut |stage, done, of| {
            match stage {
                "code" => diary.switch("code"),
                "audio" => diary.switch("audio"),
                "video" => diary.switch("video"),
                _ => {}
            }
            if stage != last.0.as_str() {
                stage_started = std::time::Instant::now();
            }
            let pct = (done * 10).checked_div(of).unwrap_or(0) * 10;
            if (stage, pct) != (last.0.as_str(), last.1) {
                let elapsed = stage_started.elapsed().as_secs_f64();
                let eta = (done > 0 && of > done && elapsed > 0.0)
                    .then(|| (of - done) as f64 / (done as f64 / elapsed));
                eprintln!("{}", json!({
                    "stage": stage, "done": done, "of": of,
                    "eta_seconds": eta,
                    "phases": plastic_render::fast_export::EXPORT_PHASES,
                }));
                last = (stage.to_string(), pct);
            }
        },
        )?;
        if delivery.subtitle_track {
            let text = vtt_text.as_deref().context("subtitle track needs the caption VTT")?;
            let captions = StagedOutput::new(&a.out.with_extension("vtt"))?;
            std::fs::write(captions.path(), text).with_context(|| format!("write staged captions {}", captions.path().display()))?;
            let muxed = StagedOutput::new(&a.out)?;
            mux_soft_subtitle(staged.path(), captions.path(), muxed.path())?;
            std::fs::rename(muxed.path(), staged.path()).with_context(|| "replace staged export with soft-subtitle mux")?;
        }
        staged.publish(|| {
            let current_sources = sources.refresh_paths(&source_project)?;
            ensure_destinations_do_not_alias_sources(&source_project, &a.project, &current_sources, &destinations())
        })?;
        let mut result = json!({ "out": a.out, "stats": report.stats, "mattes": mattes, "joins": joins.joins, "join_check_errors": joins.join_check_errors });
        if let Some(audio) = report.audio {
            result["audio"] = json!(audio);
        }
        if let Some(srt_text) = srt_text {
            let path = srt_out.as_ref().expect("SRT output accompanies SRT text").clone();
            write_srt(&path, &srt_text, || {
                let current_sources = sources.refresh_paths(&source_project)?;
                ensure_destinations_do_not_alias_sources(&source_project, &a.project, &current_sources, &destinations())
            })?;
            result["srt"] = json!(path);
        }
        if let (Some(vtt_text), Some(path)) = (vtt_text, vtt_out.as_ref()) {
            write_srt(path, &vtt_text, || {
                let current_sources = sources.refresh_paths(&source_project)?;
                ensure_destinations_do_not_alias_sources(&source_project, &a.project, &current_sources, &destinations())
            })?;
            result["vtt"] = json!(path);
        }
        Ok(result)
    })();
    diary.finish(&result);
    result
}

#[cfg(test)]
mod soft_subtitle_tests {
    use super::*;

    #[test]
    fn mov_text_mux_exposes_the_first_cue_text_and_timing() -> Result<()> {
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_nanos();
        let root = std::env::temp_dir().join(format!("plastic-subtitle-{}-{stamp}", std::process::id()));
        std::fs::create_dir(&root)?;
        let source = root.join("source.mp4");
        let captions = root.join("captions.vtt");
        let output = root.join("output.mp4");
        let generated = std::process::Command::new("ffmpeg")
            .args(["-nostdin","-v","error","-y","-f","lavfi","-i","color=c=black:s=32x32:r=24:d=1","-c:v","libx264","-pix_fmt","yuv420p"])
            .arg(&source).output().context("generate subtitle mux fixture")?;
        ensure!(generated.status.success(), "fixture ffmpeg failed: {}", String::from_utf8_lossy(&generated.stderr));
        std::fs::write(&captions, "WEBVTT\n\n00:00:00.500 --> 00:00:01.000\nSubtitle cue\n")?;
        mux_soft_subtitle(&source,&captions,&output)?;
        let probe = std::process::Command::new("ffprobe")
            .args(["-v","error","-select_streams","s:0","-show_entries","stream=codec_name","-of","default=nw=1:nk=1"])
            .arg(&output).output().context("probe soft subtitle stream")?;
        ensure!(probe.status.success(), "ffprobe failed: {}", String::from_utf8_lossy(&probe.stderr));
        assert_eq!(String::from_utf8_lossy(&probe.stdout).trim(),"mov_text");
        let decoded = std::process::Command::new("ffmpeg")
            .args(["-nostdin","-v","error","-i"]).arg(&output)
            .args(["-map","0:s:0","-f","srt","pipe:1"])
            .output().context("decode soft subtitle cue")?;
        ensure!(decoded.status.success(), "subtitle decode failed: {}", String::from_utf8_lossy(&decoded.stderr));
        let text=String::from_utf8(decoded.stdout)?;
        assert!(text.contains("00:00:00,500 --> 00:00:01,000"),"{text}");
        assert!(text.contains("Subtitle cue"),"{text}");
        std::fs::remove_dir_all(root)?;
        Ok(())
    }
}

#[cfg(test)]
mod batch_tests {
    use clap::Parser;

    #[test]
    fn review_batch_validates_timecode_against_every_preset_before_publication() -> anyhow::Result<()> {
        let dir = crate::TempDir::new()?;
        let source = dir.0.join("source.mp4");
        let output = std::process::Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-f", "lavfi", "-i", "color=s=64x64:r=60:d=0.1", "-c:v", "libx264"])
            .arg(&source).output()?;
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        let project = dir.0.join("batch.plastic");
        crate::new_project(&source, &project)?;
        let out = dir.0.join("out.mp4");
        let youtube = dir.0.join("out-youtube.mp4");
        std::fs::write(&youtube, b"previous delivery")?;
        let cli = crate::Cli::try_parse_from([
            "plastic", "export", project.to_str().unwrap(), out.to_str().unwrap(),
            "--preset", "youtube", "--preset", "reel", "--timecode", "00:00:00:45", "--no-mattes",
        ])?;
        let err = crate::run(cli.cmd).expect_err("45 is not a valid frame at 30 fps");
        assert!(err.to_string().contains("30 fps"), "{err:#}");
        assert_eq!(std::fs::read(youtube)?, b"previous delivery");
        assert!(!dir.0.join("out-reel.mp4").exists());
        Ok(())
    }

    #[test]
    fn gif_range_rejects_sub_half_millisecond_span_as_empty() -> anyhow::Result<()> {
        let dir = crate::TempDir::new()?;
        let project_path = dir.0.join("gif.plastic");
        crate::agent_cli::project(crate::agent_cli::ProjectCmd::Create {
            name: "Gif".into(), out: Some(project_path.clone()), open: false, focus: false,
            width: Some(64), height: Some(64), fps: Some(30),
        })?;
        let mut p = crate::Project::load(&project_path)?;
        p.tracks[0].items.push(plastic_core::model::Item {
            id: "t".into(), name: "t".into(), start: plastic_core::time::Time::ZERO,
            end: plastic_core::time::Time::from_millis(2000),
            content: plastic_core::model::Content::Text {
                text: "hi".into(), style: Default::default(), look: Default::default(),
            },
            hidden: false, z_index: 0.0, unsupported: Default::default(),
        });
        let cli = crate::Cli::try_parse_from([
            "plastic", "export", project_path.to_str().unwrap(), dir.0.join("out.gif").to_str().unwrap(),
            "--from", "0", "--to", "0.0004",
        ])?;
        let crate::Cmd::Export(args) = cli.cmd else { unreachable!() };
        let base = super::plan(args, false)?.base;
        let err = super::gif_range(&p, &base, 15).unwrap_err();
        assert!(err.to_string().contains("GIF time range is empty"), "{err:#}");
        Ok(())
    }
}

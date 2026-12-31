mod agent_install;
mod agent_cli;
mod agent_audio;
mod audio_edit;
mod app_shot;
mod app_windows;
mod audio_tools;
mod code_check;
mod docs;
mod export_text;
mod export_formats;
mod graphic_gate;
mod inspect;
mod interruptible;
mod jobs;
mod joins;
mod jumpcut;
mod library;
mod live_look;
mod lut_import;
mod mcp;
mod mcp_tools;
mod mcp_worker;
mod motion_cmd;
mod parity;
mod media_inspect;
mod media_tools;
mod preview;
mod relink;
mod script_diff;
mod source_captions;
mod timeline_scope;
mod transcription;
mod visual;
mod update;
mod ytdlp;
mod elevenlabs;
mod stock;
mod fonts;
mod generate;
mod premiere_cmd;
mod proxy_cmd;
mod project_sleep;
mod recipes;
mod stabilize_cmd;
mod color_cmd;
mod delivery_cmd;
mod freeze_cmd;
mod fx_cmd;
mod remote_cmd;
mod retime_cmd;
mod scopes_cmd;
mod track_cmd;

use anyhow::{Context, Result, bail, ensure};
use clap::{Parser, Subcommand};
use clap::builder::TypedValueParser as _;
use plastic_core::matte::{bind_legacy_mattes, uncovered_cutouts, unprepared_behind_subject};
use plastic_core::model::Project;
use plastic_core::plan::frame_count;
use plastic_core::preview_rate::PreviewRate;
use plastic_core::time::Time;
use plastic_core::transcript::{Heard, align_transcript, legacy_stem_sources_for};
use plastic_render::export::{ExportOptions, Frames, export, prerender_code};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::UNIX_EPOCH;

#[derive(Parser)]
#[command(name = "plastic", version, about = "Rust video editor: import, look at and export projects")]
struct Cli {
    /// Print machine-readable JSON on stdout.
    #[arg(long, global = true)]
    json: bool,
    /// Library folder. Overrides PLASTIC_LIBRARY for all commands.
    #[arg(long, global = true, value_name = "DIR")]
    root: Option<PathBuf>,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Import a project directory or bundle with project.json into a .plastic project (timeline.tsx is optional; the source is read-only).
    Import { bundle: PathBuf, #[arg(short, long)] out: PathBuf },
    /// Streams, size and frame index of a media file.
    Probe { file: PathBuf },
    /// Summary of a project.
    Show { #[arg(value_parser = library::resolve_project)] project: PathBuf },
    /// Render frames to PNG. Times in seconds, comma-separated.
    Look {
        #[arg(value_parser = library::resolve_project)] project: PathBuf,
        #[arg(long, value_delimiter = ',')]
        at: Vec<f64>,
        /// Render the saved project now, without asking the live editor.
        #[arg(long)]
        fresh: bool,
        #[arg(short, long)]
        out: Option<PathBuf>,
        /// Width in pixels; defaults to the canvas width.
        #[arg(long, value_parser = clap::value_parser!(u32).range(1..=8192))]
        width: Option<u32>,
        #[arg(long, value_parser = ["png", "jpeg", "jpg"], default_value = "png")]
        format: String,
        /// A,B: look at every --every seconds from A to B (added to --at).
        #[arg(long, value_delimiter = ',')]
        range: Vec<f64>,
        #[arg(long, default_value_t = 1.0)]
        every: f64,
        /// Also tile the frames into one contact sheet (.jpg or .png).
        #[arg(long)]
        sheet: Option<PathBuf>,
        /// Mean colour, luma and clipping of each frame.
        #[arg(long)]
        stats: bool,
        /// Also render every frame with all grades, sliders and LUTs off, into `<out>/before`; the sheet pairs them.
        #[arg(long)]
        compare: bool,
        /// An image, video or media id to measure as the target look; reports each frame's distance to it (implies --stats).
        #[arg(long)]
        reference: Option<String>,
        /// A reference video or image to compare with: also extracts its frame at each time (+ --against-offset), reports SSIM and mean difference, and with --sheet tiles reference over project.
        #[arg(long, conflicts_with_all = ["compare", "reference"])]
        against: Option<String>,
        /// Seconds added to each timeline time to get the reference time.
        #[arg(long, default_value_t = 0.0, allow_negative_numbers = true, requires = "against")]
        against_offset: f64,
        /// The frames are read once and deleted: write them fast instead of small.
        #[arg(skip)]
        throwaway: bool,
    },
    /// Export the project (or a time range of it) to MP4.
    Render {
        #[arg(value_parser = library::resolve_project)] project: PathBuf,
        #[arg(short, long)]
        out: PathBuf,
        /// Start second.
        #[arg(long)]
        from: Option<f64>,
        /// End second.
        #[arg(long)]
        to: Option<f64>,
        #[arg(long, default_value_t = 20, conflicts_with_all = ["alpha", "presets"])]
        bitrate: u32,
        #[arg(long, default_value_t = 4)]
        code_workers: usize,
        /// h264, hevc, pro_res (ProRes 422 HQ in a .mov) or vp9 (VP9 + Opus in a .webm).
        #[arg(long, default_value = "h264", conflicts_with_all = ["alpha", "presets"])]
        codec: String,
        /// Output size such as 3840x2160 or 1280x720 (layout scales with height).
        #[arg(long)]
        size: Option<String>,
        /// Output frame rate: 24, 25, 30, 50 or 60.
        #[arg(long)]
        fps: Option<u32>,
        /// Do not first prepare mattes for behind-subject items (see `plastic mattes`).
        #[arg(long)]
        no_mattes: bool,
        /// Normalize export audio to an integrated loudness target in LUFS.
        #[arg(long, allow_hyphen_values = true)]
        target_lufs: Option<f64>,
        /// Apply a true-peak limiter at this dBTP ceiling.
        #[arg(long, allow_hyphen_values = true)]
        limiter_ceiling_dbtp: Option<f64>,
        /// Write a sibling SRT file from the edited visible caption track.
        #[arg(long)]
        srt: bool,
        #[arg(skip)]
        srt_out: Option<PathBuf>,
        /// Export a clean picture without timeline captions.
        #[arg(long)]
        clean: bool,
        #[command(flatten)]
        delivery: delivery_cmd::DeliveryArgs,
    },
    /// Saved revisions of the project, newest first (every CLI save records one).
    History { #[arg(value_parser = library::resolve_project)] project: PathBuf },
    /// Restore the newest revision, or a given one; the current state becomes a revision too.
    Undo { #[arg(value_parser = library::resolve_project)] project: PathBuf, rev: Option<u64> },
    /// Add, list, remove or relink media.
    Media {
        #[command(subcommand)]
        cmd: MediaCmd,
    },
    /// Loudness (EBU R128) and levels of the project mix or one media file.
    Audio {
        #[command(subcommand)]
        cmd: AudioCmd,
    },
    /// Projects in the library (`~/Movies/plastic`, or $PLASTIC_LIBRARY) and the current directory. Any command also takes a project's bare name.
    Projects {
        /// Library folder to list instead of the default.
        #[arg(long)]
        root: Option<PathBuf>,
    },
    /// Create, find, or manage projects in the local library.
    Project { #[command(subcommand)] cmd: agent_cli::ProjectCmd },
    /// Export a local video, GIF, or editable timeline using the parallel segmented pipeline with resumable caching.
    Export(export_formats::Args),
    /// Read or stop background export jobs.
    Jobs { #[command(subcommand)] cmd: jobs::JobsCmd },
    /// Download one or more media links without adding them to a project.
    Download(agent_cli::DownloadArgs),
    /// Check the external tools used by plastic.
    Doctor,
    /// Capture the open editor window as a PNG.
    Screenshot {
        /// PNG path, or a project name in the legacy project-first form.
        out_or_project: String,
        project_or_out: Option<String>,
    },
    /// List the built-in help topics or print one as Markdown.
    Docs { topic: Option<String> },
    /// Install the plastic skill for local coding agents.
    Skills { #[command(subcommand)] cmd: agent_install::InstallCmd },
    /// Check for updates or build and install Plastic from source.
    Update(update::UpdateArgs),
    /// Run the Parity verifiers and write a ledger report; --svg/--readme refresh the heatmap.
    Parity {
        #[arg(long)]
        area: Option<String>,
        #[arg(long)]
        id: Option<String>,
        #[arg(long)]
        report: Option<PathBuf>,
        #[command(flatten)]
        mode: parity::RunModeArgs,
        /// Run up to this many verifier jobs at once (default: half the CPUs, at most six).
        #[arg(long, value_name = "N", conflicts_with = "from_report")]
        jobs: Option<std::num::NonZeroUsize>,
        /// Skip a runner kind. Its obligations stay open unless excluded.
        #[arg(long = "skip-kind", value_enum, conflicts_with = "from_report")]
        skip_kinds: Vec<parity::VerifierKind>,
        /// Write the full parity heatmap as SVG.
        #[arg(long, conflicts_with_all = ["area", "id"])]
        svg: Option<PathBuf>,
        /// Refresh the parity block in a README.
        #[arg(long, conflicts_with_all = ["area", "id"])]
        readme: Option<PathBuf>,
        /// Use a complete JSON report without rerunning any verifiers.
        #[arg(long, conflicts_with_all = ["area", "id", "report"])]
        from_report: Option<PathBuf>,
        #[command(flatten)]
        ledger: parity::LedgerPublishArgs,
    },
    /// Export the saved transcript as subtitles or text, in timeline time (run `transcribe` first).
    Transcript {
        #[command(subcommand)]
        cmd: TranscriptCmd,
    },
    /// Check a graphic without a project: lint it, render frames across its duration and tile them into a contact sheet.
    Code {
        #[command(subcommand)]
        cmd: CodeCmd,
    },
    /// Find a spoken phrase in the transcript (run `transcribe` first); returns timeline times.
    Search { #[arg(value_parser = library::resolve_project)] project: PathBuf, phrase: String },
    /// Generate narration (macOS system voices or ElevenLabs) and place it on the timeline; --captions adds word-timed captions.
    Voice {
        #[arg(value_parser = library::resolve_project)] project: PathBuf,
        text: String,
        /// Timeline second to start at.
        #[arg(long, default_value_t = 0.0)]
        at: f64,
        /// A voice from `plastic voices` (default: the system voice, or George on ElevenLabs). ElevenLabs takes a voice_id or part of a name.
        #[arg(long)]
        voice: Option<String>,
        /// Audio track id or name to place it on (created if missing; default: "Narration").
        #[arg(long)]
        track: Option<String>,
        #[arg(long)]
        captions: bool,
        #[command(flatten)]
        engine: VoiceEngineArgs,
    },
    /// Change any properties of one item with a JSON patch, e.g. '{"look":{"opacity":0.5}}' or '{"text":"Hi"}'.
    Set {
        #[arg(value_parser = library::resolve_project)] project: PathBuf,
        item: String,
        patch: String,
        #[arg(long)]
        expect_rev: Option<String>,
    },
    /// List or place built-in motion templates.
    Motion {
        #[command(subcommand)]
        cmd: motion_cmd::MotionCmd,
    },
    /// Add a React/TSX motion graphic (default export `Graphic({ time, frame, fps, width, height, assets })`) and place it.
    Graphic {
        #[arg(value_parser = library::resolve_project)] project: PathBuf,
        file: PathBuf,
        #[arg(long, default_value_t = 0.0)]
        at: f64,
        #[arg(long, default_value_t = 5.0)]
        duration: f64,
        /// Existing video track name or ID (default: a "Graphics" track on top).
        #[arg(long)]
        track: Option<String>,
        /// Compatibility flag. Graphics are always checked before placement.
        #[arg(long)]
        check: bool,
        /// Project media (id or name) or a file the graphic reads as `assets.<name>`: name=media[,in=SECONDS][,loop][,matte]. Repeatable.
        #[arg(long = "asset")]
        assets: Vec<String>,
    },
    /// Copy a video item onto a "Cutout" track above it that shows only the person or foreground object (Apple Vision matte).
    /// Titles on tracks between the cutout and the original then sit behind the subject.
    Cutout {
        #[arg(value_parser = library::resolve_project)] project: PathBuf,
        item: String,
        /// Keep the background and drop the subject instead.
        #[arg(long)]
        invert: bool,
        /// Put the copy on this existing track instead of a new Cutout track. Fails if it would overlap an item there.
        #[arg(long, conflicts_with = "in_place")]
        track: Option<String>,
        /// Set the matte on the item itself instead of adding a copy (the item then shows only the subject).
        #[arg(long)]
        in_place: bool,
        /// What to isolate: person (default) or foreground object.
        #[arg(long, value_enum, default_value_t = agent_cli::SubjectKind::Person)]
        subject: agent_cli::SubjectKind,
    },
    /// A small 720p MP4 of the edit (or a range) for a quick look; unchanged 2 s segments are reused from a cache.
    Preview {
        #[arg(value_parser = library::resolve_project)] project: PathBuf,
        #[arg(long)]
        from: Option<f64>,
        #[arg(long)]
        to: Option<f64>,
        /// Default: <project>/.plastic/preview.mp4
        #[arg(short, long)]
        out: Option<PathBuf>,
        /// Do not first prepare mattes for behind-subject items (see `plastic mattes`).
        #[arg(long)]
        no_mattes: bool,
    },
    /// Talk to the open editor (`plastic open`): read its playhead, selection and export state, or drive it.
    App {
        #[command(subcommand)]
        cmd: AppCmd,
    },
    /// Prepare person mattes for every behind-subject code/caption item, so the people beneath draw in front of it.
    /// Each cutout covers only the clips' overlap with the item, and cutouts share one track per source track.
    Mattes {
        #[arg(value_parser = library::resolve_project)] project: PathBuf,
        /// Only prepare mattes inside this timeline range, FROM,TO seconds. Repeatable.
        #[arg(long = "range", value_parser = parse_range)]
        ranges: Vec<(f64, f64)>,
    },
    /// Place a synthesized sound effect: whoosh, riser, hit, click, pop or ding.
    Sfx {
        #[arg(value_parser = library::resolve_project)] project: PathBuf,
        kind: String,
        #[arg(long, default_value_t = 0.0)]
        at: f64,
        /// Seconds (default: the effect's natural length).
        #[arg(long)]
        duration: Option<f64>,
        #[arg(long, default_value_t = 80)]
        volume: u32,
    },
    /// Place a synthesized music bed (calm, upbeat or tense) under the edit.
    Music {
        #[arg(value_parser = library::resolve_project)] project: PathBuf,
        mood: String,
        #[arg(long, default_value_t = 0.0)]
        from: f64,
        /// End second (default: the end of the project).
        #[arg(long)]
        to: Option<f64>,
        #[arg(long)]
        bpm: Option<f64>,
        /// Percent; low by default so speech stays on top.
        #[arg(long, default_value_t = 25)]
        volume: u32,
    },
    /// Voices available to `plastic voice`: macOS system voices, or with --engine elevenlabs your ElevenLabs voices and its shared library.
    Voices {
        /// Only names containing this text (ElevenLabs also matches descriptions and labels, e.g. "indian male energetic").
        #[arg(long)]
        search: Option<String>,
        /// Only this language, e.g. en or en_GB.
        #[arg(long)]
        language: Option<String>,
        #[arg(long, value_enum, default_value = "say")]
        engine: VoiceEngine,
        /// Most ElevenLabs voices to return.
        #[arg(long, default_value_t = 25)]
        limit: usize,
    },
    /// Search stock photos, videos or CC audio (Pexels with a key, else Openverse) and return direct URLs with license and credit; add one with `plastic media add <project> <url>`.
    Stock(stock::Args),
    /// Search Google Fonts (open-source) with a specimen sheet, and install a family for code graphics and text.
    Fonts {
        #[command(subcommand)]
        cmd: fonts::Cmd,
    },
    /// Change the frame shape (e.g. 9:16 for a vertical version); background clips are refilled to cover the frame.
    Reframe {
        #[arg(value_parser = library::resolve_project)] project: PathBuf,
        #[arg(long)]
        aspect: String,
        /// Follow detected subjects with editable position keyframes.
        #[arg(long)]
        track_subject: bool,
        /// Only follow this track while it sits in a layout slot.
        #[arg(long, requires = "track_subject")]
        slot_track: Option<String>,
        /// Write a new project here instead of changing this one.
        #[arg(short, long)]
        out: Option<PathBuf>,
    },
    /// Check that every file read during import is unchanged.
    VerifyOriginals { #[arg(value_parser = library::resolve_project)] project: PathBuf },
    /// Apply edit ops from a JSON array (move, trim_start, trim_end, split, delete); "-" reads stdin.
    Edit {
        #[arg(value_parser = library::resolve_project)] project: PathBuf,
        #[arg(long)]
        ops: PathBuf,
        #[arg(long)]
        dry_run: bool,
        /// Refuse unless the project is still at this revision (from `plastic show`), so a stale edit never clobbers newer work.
        #[arg(long)]
        expect_rev: Option<String>,
    },
    /// The whole project as JSON for agents: print it, check an edited copy, or apply one.
    Source {
        #[command(subcommand)]
        cmd: SourceCmd,
    },
    /// Problems that would stop or spoil an export: broken references, missing files, unsupported attributes.
    Verify {
        #[arg(value_parser = library::resolve_project)]
        project: PathBuf,
        /// Repair audio joins and picture flashes in one undo step.
        #[arg(long, alias = "snap-joins")]
        fix_joins: bool,
        /// Allow repair to rejoin clips and restore source removed by earlier edits.
        #[arg(long, requires = "fix_joins")]
        allow_heal: bool,
        #[command(flatten)]
        options: timeline_scope::VerifyOptions,
    },
    /// Let an iPhone control Plastic on this Mac: pair, list or remove phones.
    Remote { #[command(subcommand)] cmd: remote_cmd::RemoteCmd },
    /// Serve MCP over stdio, or register the server with local agents.
    Mcp { #[command(subcommand)] cmd: Option<agent_install::InstallCmd> },
    /// Open the project in the editor window and wait until it closes.
    Open {
        #[arg(value_parser = library::resolve_project)] project: PathBuf,
        #[arg(long)]
        at: Option<f64>,
        /// Bring the project window forward.
        #[arg(long)]
        focus: bool,
    },
    /// Start a project from one recording (video with its own audio).
    New {
        video: PathBuf,
        #[arg(short, long)]
        out: PathBuf,
    },
    /// Transcribe the project's audio (whisper, on device); --captions rebuilds the caption track.
    Transcribe {
        #[arg(value_parser = library::resolve_project)] project: PathBuf,
        #[arg(long)]
        captions: bool,
        /// A language code such as en, or "auto" to detect it (the output reports the language used).
        #[arg(long, default_value = "en")]
        language: String,
        /// Most words per caption line.
        #[arg(long, default_value_t = 6)]
        words: usize,
        /// Caption preset id, such as classic-v2 or word-pop.
        #[arg(long, default_value = plastic_render::caption::NEW_CAPTION_PRESET)]
        preset: String,
    },
    /// Fit an item's colour sliders so its frame moves toward a reference image's look (exposure, contrast, cast, saturation).
    Grade {
        #[arg(value_parser = library::resolve_project)] project: PathBuf,
        item: String,
        /// Image, video or media id.
        #[arg(long)]
        reference: String,
        /// Timeline second to measure (default: the middle of the item).
        #[arg(long)]
        at: Option<f64>,
        /// 0..1: how far to move toward the fitted grade.
        #[arg(long, default_value_t = 1.0)]
        strength: f32,
        #[arg(long)]
        dry_run: bool,
    },
    /// Screenshot a web page (first screen at 1440x900 @2x, or --full-page / --selector); with --project it is added as media.
    Capture {
        #[arg(required = true, num_args = 1..)]
        urls: Vec<String>,
        #[arg(long)]
        out: Option<PathBuf>,
        #[arg(long, value_parser = library::resolve_project)]
        project: Option<PathBuf>,
        #[arg(long)]
        full_page: bool,
        /// Load the page and everything in it only from public internet addresses.
        #[arg(long)]
        public_only: bool,
        /// Retain the page's normal motion preference.
        #[arg(long)]
        full_motion: bool,
        #[arg(long)]
        selector: Option<String>,
        #[arg(long, default_value_t = 1440)]
        width: u32,
        #[arg(long, default_value_t = 900)]
        height: u32,
        #[arg(long, default_value_t = 2.0)]
        scale: f32,
        /// light, dark, force-dark, or system.
        #[arg(long, default_value = "light", value_parser = ["light", "dark", "force-dark", "system"])]
        theme: String,
        #[arg(long, default_value_t = 0.0)]
        wait: f32,
    },
    /// Copy the project and its media into a portable folder or one .plasticproj file.
    Package {
        #[arg(value_parser = library::resolve_project)] project: PathBuf,
        #[arg(short, long)]
        out: PathBuf,
    },
    /// Rebuild the caption track from the saved transcript (no re-transcribing).
    Captions {
        #[arg(value_parser = library::resolve_project)] project: PathBuf,
        #[arg(long, default_value_t = 6)]
        words: usize,
        #[arg(long, default_value = plastic_render::caption::NEW_CAPTION_PRESET)]
        preset: String,
    },
    /// Ripple-delete dead air, filler words, or repeated takes.
    Jumpcut(jumpcut::Options),
    /// Generate media for a project.
    Generate { #[command(subcommand)] cmd: generate::GenerateCmd },
    /// List, inspect or install a local recipe.
    Recipes { #[command(subcommand)] cmd: recipes::RecipesCmd },
    /// Set or show pro effects on one item (keyer, mask, secondary grade, filters, styles, shake, echo, tilt, track matte).
    Fx { #[command(subcommand)] cmd: fx_cmd::FxCmd },
    /// Track a point or faces in a video item.
    Track(track_cmd::Args),
    /// Set a speed ramp or frame interpolation on an item.
    Retime(retime_cmd::Args),
    /// Hold one frame of an item for a time.
    Freeze(freeze_cmd::Args),
    /// Waveform, vectorscope, parade and histogram of rendered frames.
    Scopes(scopes_cmd::Args),
    /// One-shot colour fixes written as editable sliders.
    Color { #[command(subcommand)] cmd: color_cmd::ColorCmd },
}

#[derive(Subcommand)]
enum TranscriptCmd {
    /// Write the transcript as srt, vtt or txt cues in timeline time.
    Export {
        #[arg(value_parser = library::resolve_project)]
        project: PathBuf,
        #[arg(long, default_value = "srt")]
        format: String,
        #[arg(short, long)]
        out: PathBuf,
        /// Most words per cue.
        #[arg(long, default_value_t = 6)]
        words: usize,
    },
}

#[derive(Subcommand)]
enum CodeCmd {
    /// Lint a .tsx graphic (exit 1 with the `[rule]` messages), then render frames across --duration into a contact sheet.
    Check {
        /// A TSX file, or "-" to read the graphic from stdin.
        file: PathBuf,
        #[arg(long, default_value_t = 5.0)]
        duration: f64,
        #[arg(long, default_value_t = 1920)]
        width: u32,
        #[arg(long, default_value_t = 1080)]
        height: u32,
        /// Frame rate the graphic sees as `fps`; `frame` is `round(time * fps)`.
        #[arg(long, default_value_t = 30)]
        fps: u32,
        /// Frames to render, evenly spaced (at least 6).
        #[arg(long, default_value_t = 6)]
        frames: usize,
        /// Render these exact times instead (comma-separated seconds, each within --duration).
        #[arg(long, value_delimiter = ',', conflicts_with = "frames")]
        at: Vec<f64>,
        /// Contact sheet (.jpg or .png).
        #[arg(long)]
        sheet: Option<PathBuf>,
        /// Keep the rendered frames in this folder.
        #[arg(long)]
        out: Option<PathBuf>,
        /// Project media is not available here: name=file[,in=SECONDS][,loop][,matte]. Repeatable.
        #[arg(long = "asset")]
        assets: Vec<String>,
        /// Lint and compile without drawing sample frames.
        #[arg(long, conflicts_with_all = ["sheet", "out"])]
        no_render: bool,
    },
}

#[derive(Subcommand)]
enum SourceCmd {
    /// The whole project as JSON, or with --tsx as a reference-style timeline.tsx.
    Print {
        #[arg(value_parser = library::resolve_project)] project: PathBuf,
        #[arg(long)]
        tsx: bool,
        /// First line of canonical TSX (one-based).
        #[arg(long)]
        from: Option<std::num::NonZeroUsize>,
        /// Maximum number of TSX lines.
        #[arg(long)]
        lines: Option<std::num::NonZeroUsize>,
        #[command(flatten)]
        filter: timeline_scope::SourceFilter,
    },
    /// Validate the bundle's timeline.tsx or an explicit file ("-" reads stdin).
    Check {
        #[arg(value_parser = library::resolve_project)] project: PathBuf,
        #[arg(default_value = "", value_parser = source_path_parser())]
        file: PathBuf,
        /// Run the .tsx as a generator script (loops, helpers) instead of parsing literals.
        #[arg(long)]
        eval: bool,
        /// Who wins an item changed both in the file and since it was printed: file or editor.
        #[arg(long, default_value = "file")]
        prefer: String,
    },
    /// Apply the bundle's timeline.tsx or an explicit file ("-" reads stdin).
    Apply {
        #[arg(value_parser = library::resolve_project)] project: PathBuf,
        #[arg(default_value = "", value_parser = source_path_parser())]
        file: PathBuf,
        #[arg(long)]
        expect_rev: Option<String>,
        #[arg(long)]
        eval: bool,
        #[arg(long, default_value = "file")]
        prefer: String,
    },
}

// An empty default means the bundle's file; preserve explicit non-UTF-8 paths.
fn source_path_parser() -> impl clap::builder::TypedValueParser<Value = PathBuf> {
    clap::builder::OsStringValueParser::new().map(PathBuf::from)
}

fn source_path(project: &Path, file: PathBuf) -> PathBuf {
    if file.as_os_str().is_empty() { project.join("timeline.tsx") } else { file }
}

fn read_source_arg(file: &Path) -> Result<String> {
    if file.as_os_str() == "-" {
        let mut s = String::new();
        std::io::Read::read_to_string(&mut std::io::stdin(), &mut s).context("read stdin")?;
        Ok(s)
    } else {
        std::fs::read_to_string(file).with_context(|| format!("read {}", file.display()))
    }
}

fn read_timeline_arg(project: &Path, file: &Path) -> Result<String> {
    if file == project.join("timeline.tsx") {
        plastic_core::history::read_timeline_source(project)
    } else {
        read_source_arg(file)
    }
}

// A malformed numeric field must not drop the rest of the grade. File references
// still go through LUT resolution and fail if the file cannot be used.
fn warn_malformed_grades(tree: &mut plastic_core::tsx::Tree) {
    use plastic_core::tsx::Diagnostic;
    fn retain_fields(
        value: &mut serde_json::Value,
        path: &str,
        warn: &mut dyn FnMut(&str),
        valid: impl Fn(&str, &mut serde_json::Value, &str, &mut dyn FnMut(&str)) -> bool,
    ) -> bool {
        let Some(fields) = value.as_object_mut() else { return false };
        fields.retain(|key, field| {
            let path = format!("{path}.{key}");
            let keep = valid(key, field, &path, warn);
            if !keep { warn(&path); }
            keep
        });
        true
    }
    fn numeric(value: &serde_json::Value) -> bool {
        value.as_f64().is_some_and(|n| (n as f32).is_finite())
    }
    for item in tree.root.children.iter_mut().flat_map(|track| &mut track.children) {
        let mut warn = |path: &str| tree.diagnostics.push(Diagnostic {
            severity: "warning",
            line: item.line,
            message: format!("malformed {path}; field ignored"),
        });
        if let Some(grade) = item.props.get_mut("colorGrade")
            && !retain_fields(grade, "colorGrade", &mut warn, |key, field, path, warn| match key {
                "saturation" => numeric(field),
                "wheels" => retain_fields(field, path, warn, |key, wheel, path, warn| {
                    !matches!(key, "offset" | "lift" | "gamma" | "gain")
                        || retain_fields(wheel, path, warn, |key, channel, _, _| {
                            !matches!(key, "r" | "g" | "b" | "y") || numeric(channel)
                        })
                }),
                "curves" => retain_fields(field, path, warn, |key, curve, _, _| {
                    !matches!(key, "master" | "red" | "green" | "blue" | "hueVsSat"
                        | "hueVsHue" | "hueVsLum" | "lumVsSat")
                        || curve.as_array().is_some_and(|points| points.iter().all(|point| {
                            point.as_array().is_some_and(|xy| xy.len() == 2 && xy.iter().all(numeric))
                        }))
                }),
                "lut" => retain_fields(field, path, warn, |key, field, _, _| match key {
                    "intensity" => numeric(field),
                    "stage" => matches!(field.as_str(), Some("input" | "look")),
                    _ => true,
                }),
                _ => true,
            })
        {
            warn("colorGrade");
            item.props.remove("colorGrade");
        }
    }
}

fn is_tsx(file: &Path, text: &str, eval: bool) -> bool {
    let t = text.trim_start();
    eval || file.extension().is_some_and(|e| e == "tsx") || t.starts_with("//") || t.starts_with("export") || t.starts_with('<')
}

/// The project as it was at content revision `rev` (current file or a saved history revision).
fn project_at_revision(project: &Path, rev: &str) -> Result<Option<Project>> {
    let (current, current_rev) = Project::load_revision(project)?;
    if current_rev == rev {
        return Ok(Some(current));
    }
    let Ok(entries) = std::fs::read_dir(project.join(".revs")) else { return Ok(None) };
    for e in entries.flatten() {
        let path = e.path();
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if name.ends_with(".json") && !name.ends_with(".meta.json") {
            let bytes = std::fs::read(&path)?;
            if hex::encode(&Sha256::digest(&bytes)[..6]) == rev {
                return Project::from_bytes(&bytes).with_context(|| format!("revision {rev}")).map(Some);
            }
        }
    }
    Ok(None)
}

/// Parses (or evaluates) a timeline.tsx and merges it onto the current project against the revision it was printed from.
fn tsx_candidate(project: &Path, (current, current_rev): (&Project, &str), file: &Path, text: &str, eval: bool, prefer: &str, apply: bool) -> Result<(plastic_core::tsx::Applied, Vec<lut_import::LutImport>)> {
    let prefer_file = match prefer {
        "file" => true,
        "editor" => false,
        other => bail!("--prefer is file or editor, not {other}"),
    };
    let header_rev = mcp::source_revision(text)?.map(str::to_string);
    let base = match &header_rev {
        Some(rev) if rev == current_rev => Some(current.clone()),
        Some(rev) => Some(project_at_revision(project, rev)?.with_context(|| format!("revision {rev} from the file header is not in this project's history; print the source again"))?),
        None => None,
    };
    let dir = if file.as_os_str() == "-" { project.to_path_buf() } else { file.parent().filter(|d| !d.as_os_str().is_empty()).map_or_else(|| PathBuf::from("."), Path::to_path_buf) };
    let fit = |p: &mut Project, id: &str, request: &plastic_core::tsx::GradeMatch| {
        plastic_render::color_match::resolve(p, project, id, request)
    };
    let result = (|| -> Result<_> {
        let mut tree = if eval {
            if file.as_os_str() == "-" { plastic_core::tsx::eval_tree(&repo_root(), None, Some(text))? } else { plastic_core::tsx::eval_tree(&repo_root(), Some(file), None)? }
        } else {
            plastic_core::tsx::parse(text)?
        };
        warn_malformed_grades(&mut tree);
        let (imports, errors) = lut_import::resolve(&mut tree, project, &dir)?;
        if apply {
            plastic_core::history::with_asset_write(project, || lut_import::publish(project, &imports))?;
        }
        let applied = (|| {
            ensure!(errors.is_empty(), "{}", errors.join("\n"));
            plastic_core::tsx::apply_with_grade_match(base.as_ref(), current, tree, &dir, prefer_file, fit)
        })().map_err(|error| if apply { lut_import::report_rejected(error, &imports) } else { error })?;
        Ok((applied, imports))
    })();
    result.map_err(|e| anyhow::anyhow!("not applied, the project is unchanged:\n{e:#}"))
}

fn diag_json(a: &plastic_core::tsx::Applied) -> serde_json::Value {
    json!(a.diagnostics.iter().map(|d| json!({ "severity": d.severity, "line": d.line, "message": d.message })).collect::<Vec<_>>())
}

/// Short content hash of the project file: the revision an agent read.
#[cfg(test)]
fn revision_of(project: &Path) -> Result<String> {
    let bytes = std::fs::read(project.join("project.json")).with_context(|| format!("read {}", project.join("project.json").display()))?;
    Ok(hex::encode(&Sha256::digest(&bytes)[..6]))
}

fn revision_for_project(project: &Project) -> Result<String> {
    let bytes = serde_json::to_vec_pretty(&plastic_core::model::ProjectFile::new(project.clone()))?;
    Ok(plastic_core::merge::revision(&bytes))
}

/// The project and its revision, which must be `expect` when given (`--expect-rev`).
fn load_at(project: &Path, expect: Option<&str>) -> Result<(Project, String)> {
    let (p, now) = Project::load_revision(project)?;
    if let Some(want) = expect
        && now != want
    {
        bail!("project changed since revision {want} (now {now}); re-read it and retry");
    }
    Ok((p, now))
}

/// Parses an edited project JSON (the envelope or the bare project) and lists what is wrong with it.
fn parse_source(text: &str, dir: &Path) -> Result<(Project, Vec<String>)> {
    let value: serde_json::Value = serde_json::from_str(text).context("not valid JSON")?;
    // Accept checked saved-file envelopes, `source print` output, or a bare
    // project. The envelope path validates the format marker/version before
    // any project decoding; bare projects share core's compatibility parser.
    let p = if value.get("format").is_some() {
        Project::parse_enveloped(text.as_bytes())?
    } else {
        let inner = if value.get("project").is_some() && value.get("revision").is_some() {
            ensure!(
                value.as_object().is_some_and(|object| object.len() == 2),
                "source print envelope must contain exactly revision and project"
            );
            if !value.get("revision").is_some_and(serde_json::Value::is_string) {
                bail!("source print revision must be a string");
            }
            value.get("project").cloned().unwrap()
        } else {
            value
        };
        Project::parse_bare(&serde_json::to_vec(&inner)?)
            .context("does not match the plastic project shape")?
    };
    let mut problems = p.problems();
    let mut ids = std::collections::HashSet::new();
    for i in p.tracks.iter().flat_map(|t| &t.items) {
        if !ids.insert(i.id.as_str()) {
            problems.push(format!("item id {} is used twice", i.id));
        }
    }
    for (id, m) in &p.media {
        problems.extend(missing_source_media(&p, dir, id, m));
    }
    Ok((p, problems))
}

fn missing_source_media(p: &Project, dir: &Path, id: &str, m: &plastic_core::model::Media) -> Option<String> {
    (!matches!(m.kind, plastic_core::model::MediaKind::Code { .. })
        && !p.media_path(dir, id).is_some_and(|f| f.exists()))
        .then(|| format!("media {id} file is missing: {}", m.path.display()))
}

#[derive(Subcommand)]
enum AppCmd {
    /// Open a project in the editor and return without waiting for it to close.
    Open {
        #[arg(value_parser = library::resolve_project)]
        project: PathBuf,
        #[arg(long)]
        at: Option<f64>,
        /// Bring the project window forward.
        #[arg(long)]
        focus: bool,
    },
    /// Playhead, selection, playback, unsaved changes and export progress of the open editor.
    Context { #[arg(value_parser = library::resolve_project)] project: Option<PathBuf> },
    /// Bring an existing editor window forward and wake its preview.
    Switch { #[arg(value_parser = library::resolve_project)] project: PathBuf },
    /// Close an editor window if it has no unsaved edits or work in progress.
    Close { #[arg(value_parser = library::resolve_project)] project: Option<PathBuf> },
    /// Export the editor's live timeline without a dialog or focus change.
    Export {
        out: PathBuf,
        #[arg(value_parser = library::resolve_project)]
        project: Option<PathBuf>,
        #[arg(long)]
        no_wait: bool,
    },
    Seek {
        /// Timeline seconds, or a project name before seconds in the legacy form.
        seconds_or_project: String,
        project_or_seconds: Option<String>,
    },
    Play {
        #[arg(value_parser = library::resolve_project)]
        project: Option<PathBuf>,
        /// Preview playback speed; omission leaves the current session rate unchanged.
        #[arg(long)]
        rate: Option<PreviewRate>,
    },
    Pause { #[arg(value_parser = library::resolve_project)] project: Option<PathBuf> },
    /// Pause and release preview resources without closing the project.
    Sleep { #[arg(value_parser = library::resolve_project)] project: Option<PathBuf> },
    /// Restore a sleeping project's preview without bringing it forward.
    Wake { #[arg(value_parser = library::resolve_project)] project: Option<PathBuf> },
    Select { #[arg(value_parser = library::resolve_project)] project: PathBuf, item: String },
    /// A PNG of the open editor's window.
    Screenshot {
        #[arg(value_parser = library::resolve_project)]
        project: Option<PathBuf>,
        #[arg(short, long)]
        out: PathBuf,
    },
    /// Re-read the project from disk (after an agent's edit).
    Reload { #[arg(value_parser = library::resolve_project)] project: PathBuf },
    /// Send a prompt to the open editor's Chat panel without taking focus.
    Chat(mcp_tools::app_chat::Args),
}

/// The editor's published state (`<project>/.plastic/app.json`, written by plastic-preview), if it is running.
fn app_state(project: &Path) -> Result<serde_json::Value> {
    let path = project.join(".plastic").join("app.json");
    let state: serde_json::Value = std::fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .with_context(|| format!("plastic is not open on {}; run `plastic open {}`", project.display(), project.display()))?;
    let alive = state["pid"].as_i64().filter(|pid| (2..=i64::from(i32::MAX)).contains(pid)).is_some_and(|pid| std::process::Command::new("/bin/kill").args(["-0", &pid.to_string()]).stderr(std::process::Stdio::null()).status().is_ok_and(|s| s.success()));
    if !alive {
        bail!("plastic is not open on {} (its last window has closed); run `plastic open {}`", project.display(), project.display());
    }
    Ok(state)
}

/// Sends one command to the open editor and waits (up to 5 s) until it reports having run it.
fn app_command(project: &Path, cmd: serde_json::Value) -> Result<serde_json::Value> {
    live_look::command(project, cmd)
}

#[derive(Subcommand)]
enum MediaCmd {
    /// Add a file or a link (direct media or a site yt-dlp supports). With --track, place it at --at seconds.
    #[command(name = "add")]
    AddCli(media_tools::AddArgs),
    /// Report percent and estimated seconds remaining for a queued import proxy.
    ProxyJob { id: String },
    /// Analyze camera motion and optionally apply stabilization to every use of the source.
    Stabilize {
        #[arg(value_parser = library::resolve_project)] project: PathBuf,
        media: String,
        /// Stabilization behavior.
        #[arg(long, value_parser = ["lock", "smooth"], default_value = "lock")]
        mode: String,
        /// Correction strength, from 0 to 1.
        #[arg(long, default_value_t = 1.0, value_parser = stabilize_cmd::parse_strength)]
        strength: f32,
        /// Maximum allowed crop zoom.
        #[arg(long, default_value_t = 1.25, value_parser = stabilize_cmd::parse_max_zoom)]
        max_zoom: f32,
        /// Read an existing cached analysis only; never refresh or modify the project.
        #[arg(long, conflicts_with_all = ["refresh", "apply_all"])]
        report: bool,
        /// Start of the report window in source seconds.
        #[arg(long, requires = "report")]
        from: Option<f64>,
        /// End of the report window in source seconds, exclusive.
        #[arg(long, requires = "report")]
        to: Option<f64>,
        /// Explicitly recompute the source analysis.
        #[arg(long)]
        refresh: bool,
        /// Apply these settings to every timeline use of the media as one undo step.
        #[arg(long)]
        apply_all: bool,
        #[command(flatten)]
        pro: stabilize_cmd::ProArgs,
    },
    // The MCP dispatcher uses this typed variant without parsing command-line options.
    #[command(skip)]
    Add {
        project: PathBuf,
        file: PathBuf,
        files: Vec<PathBuf>,
        id: Option<String>,
        track: Option<String>,
        at: f64,
        still: f64,
        no_copy: bool,
        copy: bool,
        download: agent_cli::DownloadOptions,
    },
    #[command(visible_alias = "list")]
    Ls {
        #[arg(value_parser = library::resolve_project)] project: PathBuf,
        /// All media are listed by default.
        #[arg(long)] all: bool,
    },
    /// Remove media records and their unused import previews. Keep the originals.
    #[command(visible_alias = "remove")]
    Rm { #[arg(value_parser = library::resolve_project)] project: PathBuf, id: String, ids: Vec<String> },
    /// Where the picture cuts: source seconds of each scene change.
    Scenes {
        file: PathBuf,
        /// With two arguments, the first is the project and this is its media id, name, or path.
        media: Option<String>,
        #[arg(long, default_value_t = 0.3)]
        threshold: f64,
    },
    /// One source frame or a run of raw video frames.
    #[command(visible_aliases = ["frame", "frames"])]
    Grab {
        file: PathBuf,
        media: Option<String>,
        #[arg(short, long)]
        out: Option<PathBuf>,
        #[command(flatten)]
        options: media_inspect::GrabOptions,
    },
    /// Tile the photos and videos in a project.
    Sheet {
        #[arg(value_parser = library::resolve_project)]
        project: PathBuf,
        media: Vec<String>,
        #[arg(short, long, default_value = "media-sheet.jpg")]
        out: PathBuf,
        #[arg(long)]
        grid: bool,
        #[arg(long, default_value_t = 4)]
        columns: usize,
        #[arg(long, default_value_t = 440)]
        tile_width: u32,
    },
    /// Measure one frame: bounds of pixels brighter than a threshold, mean colour, and colours at points.
    Measure(media_inspect::MeasureArgs),
    /// Report luma deciles of a still or video frame.
    Levels {
        #[arg(value_parser = library::resolve_project)]
        project: PathBuf,
        media: String,
        #[arg(long)]
        at: Option<f64>,
    },
    /// Evenly spaced source frames tiled into one image.
    Filmstrip {
        file: PathBuf,
        media: Option<String>,
        #[arg(long, conflicts_with_all = ["every", "at"])]
        count: Option<usize>,
        #[arg(long, conflicts_with = "at")]
        every: Option<f64>,
        #[arg(long, value_delimiter = ',')]
        at: Vec<f64>,
        #[arg(long)]
        columns: Option<usize>,
        #[arg(short, long)]
        out: Option<PathBuf>,
        #[arg(long, visible_alias = "tile-width", default_value_t = 320)]
        width: u32,
    },
    /// Probe a project media id, name, or file path.
    Probe {
        #[arg(value_parser = library::resolve_project)] project: PathBuf,
        media: String,
    },
    /// Build an Apple Vision person or object matte in source time.
    Matte(agent_cli::MatteArgs),
    /// Extract a still with the person or object on a transparent background.
    Cutout(agent_cli::MatteArgs),
    Relink {
        #[arg(value_parser = library::resolve_project)]
        project: PathBuf,
        #[arg(required_unless_present = "folder")]
        id: Option<String>,
        #[arg(required_unless_present = "folder")]
        file: Option<PathBuf>,
        #[arg(long, conflicts_with_all = ["id", "file"])]
        folder: Option<PathBuf>,
    },
    /// Build, remove or prune editing proxies without replacing the source.
    #[command(name = "proxy")]
    ProxyCli {
        #[command(flatten)]
        args: proxy_cmd::ProxyArgs,
        /// Resample the playback proxy to this frame rate in source time.
        #[arg(long, value_parser = clap::value_parser!(u32).range(1..=240), conflicts_with_all = ["remove", "prune"])]
        fps: Option<u32>,
    },
    #[command(skip)]
    Proxy(proxy_cmd::ProxyArgs),
}

#[derive(Subcommand)]
enum AudioCmd {
    /// Match two recordings by their audio. Report offset, drift and confidence.
    Sync(audio_edit::SyncArgs),
    /// Compress and true-peak limit voice into a new WAV.
    Compress(audio_edit::CompressArgs),
    /// Set or show one item's audio effects: pan, EQ, de-esser, ducking, reverb, delay, volume and low-pass keys.
    Fx(audio_edit::FxArgs),
    /// Duck every clip of a music track under speech, in one undo step.
    Duck(audio_edit::DuckArgs),
    /// Transcribe the first audio stream of one media file with local Whisper.
    Transcribe(agent_audio::TranscribeArgs),
    /// Find a phrase in cached transcripts or imported captions.
    Search {
        #[arg(value_parser = library::resolve_project)] project: PathBuf,
        phrase: String,
    },
    /// Preview word-timed captions, or write them to the timeline with --apply.
    Captions(agent_audio::CaptionArgs),
    /// Clean voice or separate stems using the local audio engine.
    Process(agent_audio::ProcessArgs),
    /// Clean a recording (noise or mains hum) into new media; --replace points its items at the clean copy.
    Clean {
        #[arg(value_parser = library::resolve_project)] project: PathBuf,
        media: String,
        #[arg(long)]
        hum: bool,
        #[arg(long)]
        replace: bool,
    },
    /// Split dialogue from its music bed, or remove echo/reverb, on device. --place puts the stems on tracks aligned
    /// with every clip that uses the media and silences the original sound. --setup installs the engine (about 2.2 GB).
    Separate {
        #[arg(value_parser = library::resolve_project, required_unless_present = "setup")]
        project: Option<PathBuf>,
        #[arg(required_unless_present = "setup")]
        media: Option<String>,
        #[arg(long, value_parser = ["dialogue", "deecho"], default_value = "dialogue")]
        mode: String,
        #[arg(long)]
        place: bool,
        #[arg(long)]
        setup: bool,
    },
    /// Scale every audible item so the mix hits a loudness target (YouTube: -14 LUFS) under a true-peak ceiling.
    Normalize {
        #[arg(value_parser = library::resolve_project)] project: PathBuf,
        #[arg(long, default_value_t = -14.0, allow_hyphen_values = true)]
        target: f64,
        #[arg(long, default_value_t = -1.0, allow_hyphen_values = true)]
        ceiling: f64,
    },
    /// Integrated LUFS, true peak and loudness range. Without --media, measures the project mix.
    Loudness {
        #[arg(value_parser = library::resolve_project)] project: PathBuf,
        media_arg: Option<String>,
        #[arg(long, conflicts_with = "media_arg")]
        media: Option<String>,
        #[arg(long)]
        from: Option<f64>,
        #[arg(long)]
        to: Option<f64>,
    },
    /// Dead air in source seconds, as `jumpcut` detects it. <media> is a media id or name, or any audio/video file.
    Silence {
        #[arg(value_parser = library::resolve_project)]
        project: PathBuf,
        media: String,
        #[arg(long, default_value_t = plastic_media::silence::DEFAULT_SILENCE_DB, allow_hyphen_values = true)]
        threshold: f32,
        #[arg(long = "min", default_value_t = 0.35)]
        min: f32,
    },
    /// Tempo and beat times of music, in source seconds. --markers puts a timeline marker on every beat of the placed clips.
    Beats {
        #[arg(value_parser = library::resolve_project)]
        project: PathBuf,
        media: String,
        #[arg(long)]
        from: Option<f64>,
        #[arg(long)]
        to: Option<f64>,
        /// Keep one beat in this many (4 is one per bar in 4/4).
        #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u32).range(1..=64))]
        every: u32,
        /// Replace the timeline's earlier beat markers with one per beat.
        #[arg(long)]
        markers: bool,
        /// Give this video, image, text or graphic item a scale kick on every beat, as keyframes.
        #[arg(long, value_name = "ITEM")]
        pulse: Option<String>,
        /// Extra size on the beat: 0.1 is 10 %.
        #[arg(long, default_value_t = 0.1, requires = "pulse")]
        amount: f32,
    },
    /// Draw a waveform PNG (min and max per column) of a media id or name, or any audio/video file.
    Waveform {
        #[arg(value_parser = library::resolve_project)]
        project: PathBuf,
        media: String,
        #[arg(short, long)]
        out: Option<PathBuf>,
        #[arg(long, default_value_t = 1600)]
        width: u32,
        #[arg(long, default_value_t = 200)]
        height: u32,
        #[arg(long)]
        from: Option<f64>,
        #[arg(long)]
        to: Option<f64>,
    },
    /// Normalized peak and RMS amplitudes, and RMS level in dBFS, per window.
    Levels {
        #[arg(value_parser = library::resolve_project)] project: PathBuf,
        media_arg: Option<String>,
        #[arg(long, conflicts_with = "media_arg")]
        media: Option<String>,
        #[arg(long, default_value_t = 200)]
        points: usize,
        #[arg(long)]
        from: Option<f64>,
        #[arg(long)]
        to: Option<f64>,
    },
}

fn parse_codec(c: &str) -> Result<plastic_media::encode::Codec> {
    serde_json::from_value(json!(c.replace('-', "_").to_lowercase())).with_context(|| format!("unknown codec {c}: use h264, hevc, pro_res or vp9"))
}

fn parse_size(s: &str) -> Result<(u32, u32)> {
    let (w, h) = s.split_once(['x', 'X']).with_context(|| format!("size {s} must look like 1920x1080"))?;
    Ok((w.trim().parse()?, h.trim().parse()?))
}

/// The file to measure: one media file, or a fresh mix of the whole project.
fn audio_source(p: &Project, dir: &Path, media: Option<&str>) -> Result<(Option<TempDir>, PathBuf)> {
    match media {
        // Same lookup as `audio silence`/`waveform`: a media id or name, or a file.
        Some(m) => Ok((None, audio_tools::source_file(p, dir, m)?)),
        None => {
            ensure_audio(p)?;
            let (tmp, wav) = mix_project(p, dir)?;
            Ok((Some(tmp), wav))
        }
    }
}

fn range_of(file: &Path, from: Option<f64>, to: Option<f64>) -> Result<Option<(f64, f64)>> {
    if from.is_none() && to.is_none() {
        return Ok(None);
    }
    let from = from.unwrap_or(0.0);
    let to = match to {
        Some(to) => to,
        None => plastic_media::probe::probe(file)?.duration,
    };
    if !from.is_finite() || !to.is_finite() || from < 0.0 || to <= from {
        bail!("audio range must be finite, nonnegative, and end after its start");
    }
    Ok(Some((from, to)))
}

fn add_file_media(p: &mut Project, file: &Path, id: Option<String>) -> Result<String> {
    use plastic_core::model::Media;
    let abs = std::fs::canonicalize(file).with_context(|| format!("resolve {}", file.display()))?;
    let name = abs.file_name().map_or(String::new(), |s| s.to_string_lossy().into_owned());
    let kind = probe_media_kind(&abs)?;
    let id = id.unwrap_or_else(|| {
        let stem: String = abs.file_stem().map_or("media".into(), |s| s.to_string_lossy().into_owned()).chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect();
        let mut id = stem.trim_matches('-').to_string();
        let mut n = 2;
        while p.media.contains_key(&id) {
            id = format!("{}-{n}", stem.trim_matches('-'));
            n += 1;
        }
        id
    });
    plastic_core::ops::add_media(p, &id, Media { name, path: abs, kind })?;
    Ok(id)
}

fn add_media_cmd(project: &Path, file: &Path, id: Option<String>, track: Option<String>, at: f64, still: f64) -> Result<serde_json::Value> {
    use plastic_core::model::*;
    let (mut p, rev) = Project::load_revision(project)?;
    if track.is_some() {
        frame_at_seconds(at, p.canvas.fps)?;
    }
    let id = add_file_media(&mut p, file, id)?;
    let root = project.canonicalize()?;
    let asset = p.media.get_mut(&id).expect("new media");
    let in_bundle = if let Ok(relative) = asset.path.strip_prefix(root) {
        asset.path = relative.to_owned();
        true
    } else {
        false
    };
    let mut placed = None;
    if let Some(track) = track {
        let Media { name, kind, .. } = p.media[&id].clone();
        if matches!(kind, MediaKind::Image { .. }) {
            frame_at_seconds(still, p.canvas.fps)?;
        }
        let duration = match kind {
            MediaKind::Video { duration, .. } | MediaKind::Audio { duration } => duration,
            _ => Time::ZERO,
        };
        // A track id, or a track name in any case ("video" finds the track named "Video").
        let track = p.tracks.iter().find(|t| t.id == track).or_else(|| p.tracks.iter().find(|t| t.name.eq_ignore_ascii_case(&track))).map_or(track, |t| t.id.clone());
        let start = checked_seconds(at)?;
        let len = match kind {
            MediaKind::Image { .. } => checked_seconds(still)?,
            _ => duration,
        };
        let content = match kind {
            MediaKind::Video { has_audio, .. } => Content::Video { audio_source: None, media: id.clone(), src_in: Time::ZERO, audio: has_audio.then_some(Gain::UNITY), look: Look::default(), speed: Default::default(), },
            MediaKind::Image { .. } => Content::Image { media: id.clone(), look: Look::default() },
            _ => Content::Audio { media: id.clone(), src_in: Time::ZERO, gain: Gain::UNITY, speed: Default::default(), },
        };
        let item = Item { id: String::new(), name, start, end: start + len, content, unsupported: Default::default(), hidden: Default::default(), z_index: Default::default(), };
        placed = plastic_core::ops::apply(&mut p, &plastic_core::ops::Op::Insert { track, item: Box::new(item) })?;
    }
    let label = format!("media add {id}");
    if placed.is_some() {
        save_timeline(&p, project, &label, &rev)?;
    } else {
        save(&p, project, &label, &rev)?;
    }
    Ok(json!({ "media": id, "item": placed, "storage": if in_bundle { "bundle" } else { "reference" } }))
}

/// Canvas for an aspect ratio, keeping 1080 on the short side like the reference editor's presets.
fn canvas_for(aspect: &str) -> Result<(u32, u32)> {
    Ok(match aspect {
        "16:9" => (1920, 1080),
        "9:16" => (1080, 1920),
        "1:1" => (1080, 1080),
        "4:5" => (1080, 1350),
        "4:3" => (1440, 1080),
        "3:4" => (1080, 1440),
        other => bail!("aspect {other} is not one of 16:9, 9:16, 1:1, 4:5, 4:3, 3:4"),
    })
}

/// Changes the canvas and refills untransformed background media not already fit by a layout slot.
fn reframe(p: &mut Project, aspect: &str) -> Result<()> {
    use plastic_core::layout::Frame;
    use plastic_core::model::{Content, KeyProp, Keyframe, KeyframeTrack, MediaKind, TrackKind, Transform};
    let (w, h) = canvas_for(aspect)?;
    p.canvas.width = w;
    p.canvas.height = h;
    let Some(bottom) = p.tracks.iter().rposition(|t| t.kind == TrackKind::Video) else { return Ok(()) };
    let track = &p.tracks[bottom];
    // A binding can change only at a visible switch boundary. Resolve precedence
    // like the renderer, including switches that start after the clip does.
    let mut boundaries: Vec<_> = p.tracks.iter()
        .filter(|t| t.visible && t.kind == TrackKind::Layout)
        .flat_map(|t| &t.items)
        .filter(|i| !i.hidden && matches!(i.content, Content::LayoutSwitch { .. }))
        .flat_map(|i| [i.start, i.end])
        .collect();
    boundaries.sort_unstable();
    boundaries.dedup();
    let mut was_slotted = false;
    let switches: Vec<_> = boundaries.into_iter().filter_map(|at| {
        let slotted = Frame::at(p, at).slot(&track.id).is_some();
        (std::mem::replace(&mut was_slotted, slotted) != slotted).then_some((at, slotted))
    }).collect();
    let spans: Vec<_> = visual::draw_windows(track).map(|window| (window.index, window.span)).collect();

    for (index, span) in spans {
        let item = &mut p.tracks[bottom].items[index];
        let (id, look) = match &mut item.content {
            Content::Video { media, look, .. } | Content::Image { media, look } => (media, look),
            _ => continue,
        };
        if look.auto_reframe == Some(false) || look.transform != Transform::default() || look.keyframes.iter().any(|t|
            !t.keyframes.is_empty() && matches!(t.property, KeyProp::X | KeyProp::Y | KeyProp::Scale | KeyProp::Rotation))
        {
            continue;
        }
        let Some((sw, sh)) = p.media.get(id).and_then(|m| match m.kind {
            MediaKind::Video { width, height, .. } | MediaKind::Image { width, height } => Some((width as f32, height as f32)),
            _ => None,
        }) else {
            continue;
        };
        let contain = (w as f32 / sw).min(h as f32 / sh);
        let cover = (w as f32 / sw).max(h as f32 / sh);
        let scale = cover / contain;
        if scale == 1. {
            continue;
        }
        let value = |slotted| if slotted { 1. } else { scale };
        let i = switches.partition_point(|&(at, _)| at <= span.start);
        let mut current = value(i > 0 && switches[i - 1].1);
        let mut changes = switches[i..].iter().take_while(|&&(at, _)| at < span.end).peekable();
        if changes.peek().is_none() {
            look.transform.scale = current;
        } else {
            let key = |at, value| Keyframe { time: at - item.start, value, ease: None };
            let mut keyframes = vec![key(span.start, current)];
            for &(at, slotted) in changes {
                // Adjacent flicks give a hard cut without splitting the clip or its dissolve.
                if keyframes.last().is_some_and(|k| k.time != at - item.start - Time(1)) {
                    keyframes.push(key(at - Time(1), current));
                }
                current = value(slotted);
                keyframes.push(key(at, current));
            }
            look.keyframes.retain(|t| t.property != KeyProp::Scale);
            look.keyframes.push(KeyframeTrack { property: KeyProp::Scale, keyframes, ease_in_out: false, repeat: None });
        }
    }
    Ok(())
}

/// `name=media[,in=SECONDS][,loop][,matte]` as the asset name, the media, and its reference.
fn parse_asset_arg(arg: &str) -> Result<(String, &str, plastic_core::model::AssetRef)> {
    let (name, rest) = arg.split_once('=').with_context(|| format!("--asset {arg} must look like name=media[,in=SECONDS][,loop][,matte]"))?;
    let mut parts = rest.split(',');
    let target = parts.next().unwrap_or_default();
    let (mut offset, mut looping, mut matte) = (0.0, false, false);
    for part in parts {
        match part.split_once('=') {
            Some(("in", v)) => offset = v.parse().with_context(|| format!("--asset {arg}: in must be seconds"))?,
            None if part == "loop" => looping = true,
            None if part == "matte" => matte = true,
            _ => bail!("--asset {arg}: unknown option {part}"),
        }
    }
    Ok((name.to_string(), target, plastic_core::model::AssetRef::new("", offset, looping).with_matte(matte)))
}

fn graphic_cmd(project: &Path, file: &Path, at: f64, duration: f64, track: Option<String>, asset_args: &[String]) -> Result<serde_json::Value> {
    use plastic_core::model::*;
    let start = checked_seconds(at)?;
    let length = checked_seconds(duration)?;
    if length <= Time::ZERO {
        bail!("duration must be positive");
    }
    let end = Time(start.0.checked_add(length.0).context("graphic end is out of range")?);
    let source = std::fs::read_to_string(file).with_context(|| format!("read {}", file.display()))?;
    let (mut p, rev) = Project::load_revision(project)?;
    let before = p.clone();
    let stem: String = file.file_stem().map_or("graphic".into(), |s| s.to_string_lossy().into_owned());
    let mut assets = std::collections::BTreeMap::new();
    for arg in asset_args {
        let (name, target, asset) = parse_asset_arg(arg)?;
        // A project media id or name, or a file that is added to the project first.
        let media = match p.media.get(target).map(|_| target.to_string()).or_else(|| p.media.iter().find(|(_, m)| m.name == target).map(|(k, _)| k.clone())) {
            Some(m) => m,
            None => add_file_media(&mut p, Path::new(&shellexpand_home(target)), None)?,
        };
        if !matches!(p.media[&media].kind, MediaKind::Image { .. } | MediaKind::Video { .. }) {
            bail!("--asset {name}: {media} is not an image or video");
        }
        assets.insert(name, asset.with_media(media));
    }
    let (placed, id, _) = place_code_graphic(&mut p, &stem, start..end, track.as_deref(), source, assets)?;
    graphic_gate::require_clean(Some(&before), &p, project, "not added, the project is unchanged")?;
    save(&p, project, &format!("graphic {id}"), &rev)?;
    Ok(json!({ "media": id, "item": placed, "checked": true }))
}

fn place_code_graphic(
    p: &mut Project, name: &str, span: std::ops::Range<Time>, track: Option<&str>, source: String,
    assets: std::collections::BTreeMap<String, plastic_core::model::AssetRef>,
) -> Result<(String, String, String)> {
    use plastic_core::model::*;
    use plastic_core::ops::{Op, add_media, apply};
    let track = if let Some(track) = track {
        if p.tracks.iter().any(|t| t.id == track) {
            track.to_owned()
        } else {
            let mut named = p.tracks.iter().filter(|t| t.name == track);
            let first = named.next().with_context(|| format!("no track named {track:?}"))?;
            anyhow::ensure!(named.next().is_none(), "more than one track is named {track:?}; use the track ID");
            first.id.clone()
        }
    } else {
        if !p.tracks.iter().any(|t| t.id == "graphics") {
            apply(p, &Op::AddTrack { id: "graphics".into(), name: "Graphics".into(), kind: TrackKind::Video, index: 0 })?;
        }
        "graphics".into()
    };
    let id = (1..).map(|n| if n == 1 { format!("gfx-{name}") } else { format!("gfx-{name}-{n}") }).find(|id| !p.media.contains_key(id)).expect("free graphic ID");
    let kind = MediaKind::Code { source, width: p.canvas.width, height: p.canvas.height, assets };
    add_media(p, &id, Media { name: name.into(), path: PathBuf::new(), kind })?;
    let item = Item {
        id: String::new(),
        name: name.into(),
        start: span.start,
        end: span.end,
        content: Content::Code { media: id.clone(), src_in: Time::ZERO, look: Look::default() },
        hidden: false,
        z_index: 0.0,
        unsupported: Default::default(),
    };
    let placed = apply(p, &Op::Insert { track: track.clone(), item: Box::new(item) })?.context("graphic was not placed")?;
    Ok((placed, id, track))
}

/// Writes generated stereo samples into the project's media folder and places them on a named audio track.
fn place_sound(project: &Path, stem: &str, samples: &[f32], at: f64, volume: u32, track_name: &str, name: &str) -> Result<serde_json::Value> {
    use plastic_core::model::*;
    use plastic_core::ops::{Op, add_media, apply};
    if samples.is_empty() {
        bail!("nothing to place: the length must be positive");
    }
    let start = checked_seconds(at).context("--at")?;
    let duration = Time((samples.len() / 2) as i64 * plastic_core::time::FLICKS_PER_SEC / i64::from(plastic_media::sfx::RATE));
    let end = Time(start.0.checked_add(duration.0).context("sound end is out of range")?);
    let (mut p, rev) = Project::load_revision(project)?;
    let id = (1..).map(|n| format!("{stem}-{n}")).find(|id| !p.media.contains_key(id)).unwrap_or_default();
    let file = plastic_core::history::with_asset_write(project, || {
        std::fs::create_dir_all(project.join("media"))?;
        let file = reserve_output(&project.join("media"), &format!("{id}.wav"))?;
        if let Err(error) = plastic_media::sfx::write_wav(&file, samples) {
            let _ = std::fs::remove_file(&file);
            return Err(error);
        }
        Ok(file)
    })?;
    let rel = file.strip_prefix(project)?.to_path_buf();
    add_media(&mut p, &id, Media { name: format!("{id}.wav"), path: rel, kind: MediaKind::Audio { duration } })?;
    let track = match p.tracks.iter().find(|t| t.kind == TrackKind::Audio && t.name == track_name) {
        Some(t) => t.id.clone(),
        None => {
            let tid = track_name.to_lowercase();
            apply(&mut p, &Op::AddTrack { id: tid.clone(), name: track_name.into(), kind: TrackKind::Audio, index: usize::MAX })?;
            tid
        }
    };
    let item = Item {
        id: String::new(),
        name: name.into(),
        start,
        end,
        content: Content::Audio { media: id.clone(), src_in: Time::ZERO, gain: Gain { volume: volume.min(200) as _, ..Gain::UNITY }, speed: Default::default() },
        hidden: false,
        z_index: 0.0,
        unsupported: Default::default(),
    };
    let placed = apply(&mut p, &Op::Insert { track: track.clone(), item: Box::new(item) })?;
    save(&p, project, &format!("add {id}"), &rev)?;
    Ok(json!({ "media": id, "item": placed, "track": track, "seconds": duration.secs() }))
}

/// `FROM,TO` seconds.
fn parse_range(s: &str) -> Result<(f64, f64), String> {
    let (a, b) = s.split_once(',').ok_or("expected FROM,TO seconds")?;
    let (a, b): (f64, f64) = (a.trim().parse().map_err(|e| format!("{e}"))?, b.trim().parse().map_err(|e| format!("{e}"))?);
    checked_seconds(a).map_err(|e| format!("{e:#}"))?;
    checked_seconds(b).map_err(|e| format!("{e:#}"))?;
    if a < b { Ok((a, b)) } else { Err("range needs 0 <= FROM < TO".into()) }
}

fn cutout_cmd(project: &Path, item_id: &str, invert: bool, track: Option<String>, in_place: bool, subject: agent_cli::SubjectKind) -> Result<serde_json::Value> {
    let (mut p, rev) = Project::load_revision(project)?;
    let (ti, _) = plastic_core::ops::find(&p, item_id).with_context(|| format!("no item {item_id}"))?;
    let place = match (track, in_place) {
        (_, true) => CutoutPlace::InPlace,
        (Some(t), _) => CutoutPlace::Track(t),
        _ => CutoutPlace::NewTrack(cutout_track_index(&p, ti)),
    };
    let mut staged = StagedMattes::new()?;
    let (placed, track, id, frames, first) = make_cutout(&mut p, project, item_id, None, place, invert, subject.into_matte_subject(), &mut staged)?;
    let files = staged.publish(project)?;
    keep_pending_after_commit(files, save(&p, project, &format!("cutout {item_id}"), &rev))?;
    // What a generator script copies onto the item's TSX element: plastic={...}.
    let matte = serde_json::to_value(plastic_core::model::MatteRef { media: id.clone(), first, invert })?;
    let attribute = json!({ "look": { "matte": matte } });
    Ok(json!({ "item": placed, "track": track, "matte": id, "first": first.secs(), "invert": invert, "subject": subject.as_str(), "frames": frames,
        "tsx": { "plastic": attribute, "attribute": format!("plastic={{{attribute}}}") },
        "hint": "move titles to a track between the cutout and the original clip to put them behind the subject" }))
}

/// Where a cutout of a clip on track `source` goes: above that track but below every caption track above it,
/// so captions stay readable on top.
fn cutout_track_index(p: &Project, source: usize) -> usize {
    p.tracks[..source].iter().rposition(|t| t.kind == plastic_core::model::TrackKind::Caption).map_or(0, |i| i + 1)
}

/// The timeline span of `item` that shows source `from..to`; `full` is the item's whole source span.
fn trimmed_span(item: &plastic_core::model::Item, speed: plastic_core::model::Speed, full: (Time, Time), from: Time, to: Time) -> (Time, Time) {
    let rate = if speed.rate.is_finite() && speed.rate > 0.0 { f64::from(speed.rate) } else { 1.0 };
    let (a, b) = if speed.reverse { (full.1 - to, full.1 - from) } else { (from - full.0, to - full.0) };
    let offset = |t: Time| Time((t.0 as f64 / rate).round() as i64);
    let start = item.start + offset(a);
    (start, (item.start + offset(b)).max(start + Time(1)))
}

/// Where a cutout copy goes: a new Cutout track at this index, or an existing track.
enum CutoutPlace {
    NewTrack(usize),
    Track(String),
    /// No copy: set the matte on the original item.
    InPlace,
}

/// A subject-only layer of `item_id`, on a new Cutout track or an existing one.
/// Returns (placed item id, track id, matte media id, matte frames, matte `first`).
fn make_cutout(p: &mut Project, project: &Path, item_id: &str, range: Option<(Time, Time, f64)>, place: CutoutPlace, invert: bool, subject: plastic_media::matte::MatteSubject, staged: &mut StagedMattes) -> Result<(Option<String>, String, String, usize, Time)> {
    use plastic_core::model::*;
    use plastic_core::motion::source_span;
    use plastic_core::ops::{Op, add_media, apply, find};
    let (ti, ii) = find(p, item_id).with_context(|| format!("no item {item_id}"))?;
    let mut copy = p.tracks[ti].items[ii].clone();
    let Content::Video { media, src_in, speed, .. } = copy.content.clone() else { bail!("{item_id} is not a video clip") };
    if speed.reverse && range.is_none() {
        bail!("reversed clips cannot be cut out yet");
    }
    let full = source_span(speed, src_in, copy.start, copy.end, (copy.start, copy.end));
    let (from, to) = if let Some((from, to, z_index)) = range {
        speed.constant(item_id)?;
        (copy.start, copy.end) = trimmed_span(&copy, speed, full, from, to);
        copy.z_index = z_index;
        copy.unsupported.clear();
        (from, to)
    } else {
        full
    };
    match &place {
        CutoutPlace::Track(t) => {
            let dest = p.tracks.iter().position(|x| &x.id == t).with_context(|| format!("no track {t}"))?;
            ensure!(!p.tracks[dest].locked, "track {} is locked", p.tracks[dest].name);
            ensure!(p.tracks[dest].kind.accepts(&copy.content), "track {t} cannot hold this item");
            if let Some(other) = p.tracks[dest].items.iter().find(|o| o.start < copy.end && copy.start < o.end) {
                bail!("the cutout of {item_id} ({}..{}) would overlap {} on track {t} ({}..{})", copy.start.secs(), copy.end.secs(), other.id, other.start.secs(), other.end.secs());
            }
        }
        CutoutPlace::InPlace => {
            ensure!(!p.tracks[ti].locked, "track {} is locked", p.tracks[ti].name);
            let Content::Video { look, .. } = &p.tracks[ti].items[ii].content else { unreachable!() };
            ensure!(look.matte.is_none(), "{item_id} already has a matte");
        }
        CutoutPlace::NewTrack(_) => {}
    }
    let src = p.media_path(project, &media).with_context(|| format!("unknown media {media}"))?;
    let MediaKind::Video { width, height, .. } = p.media[&media].kind else { bail!("{media} is not a video") };
    let name = |id: &str| format!("{id}.mkv");
    let stem = item_id.replace('/', "-");
    let id = (1..).map(|n| format!("matte-{stem}-{n}"))
        .find(|id| !p.media.contains_key(id) && std::fs::symlink_metadata(project.join("mattes").join(name(id))).is_err())
        .unwrap_or_default();
    let name = name(&id);
    let rel = Path::new("mattes").join(&name);
    let file = staged.dir.0.join(&name);
    let m = plastic_media::matte::make_matte_with_subject(
        &repo_root(), &src, from.secs(), to.secs(), &file,
        &plastic_media::cancel::Cancel::new(),
        plastic_media::matte::MatteMode::default(),
        subject,
    )?;
    let duration = secs_to_time(m.frames as f64 / plastic_media::probe::probe(&file)?.video.map_or(30.0, |v| v.avg_fps));
    add_media(p, &id, Media { name, path: rel, kind: MediaKind::Video { width, height, duration, has_audio: false } })?;
    staged.outputs.push(file);
    if matches!(place, CutoutPlace::InPlace) {
        let first = secs_to_time(m.first);
        let Content::Video { look, .. } = &mut p.tracks[ti].items[ii].content else { unreachable!() };
        look.matte = Some(MatteRef { media: id.clone(), first, invert });
        return Ok((Some(item_id.to_string()), p.tracks[ti].id.clone(), id, m.frames, first));
    }
    let track = match place {
        CutoutPlace::InPlace => unreachable!(),
        CutoutPlace::NewTrack(index) => {
            let track = (1..).map(|n| if n == 1 { "cutout".to_string() } else { format!("cutout-{n}") }).find(|t| !p.tracks.iter().any(|x| &x.id == t)).unwrap_or_default();
            apply(p, &Op::AddTrack { id: track.clone(), name: "Cutout".into(), kind: TrackKind::Video, index })?;
            track
        }
        CutoutPlace::Track(track) => track,
    };
    copy.id = String::new();
    copy.name = format!("{} (cutout)", copy.name);
    if let Content::Video { audio, audio_source, look, src_in, .. } = &mut copy.content {
        *audio = None;
        *audio_source = None;
        if range.is_some() {
            *look = Look { matte_binding: Some(MatteBinding { clip: item_id.into(), from, to }), ..Look::default() };
            *src_in = from;
        }
        look.matte = Some(MatteRef { media: id.clone(), first: secs_to_time(m.first), invert });
    }
    let first = secs_to_time(m.first);
    let placed = apply(p, &Op::Insert { track: track.clone(), item: Box::new(copy) })?;
    Ok((placed, track, id, m.frames, first))
}

type MattePreflight<'a> = &'a dyn Fn(&Project) -> Result<()>;

fn prepare_mattes(project: &Path, preflight: MattePreflight<'_>) -> Result<Vec<serde_json::Value>> {
    let (cutouts, _) = prepare_project_mattes(project, Some(preflight), &[])?;
    Ok(cutouts)
}

fn mattes_cmd(project: &Path, ranges: &[(f64, f64)]) -> Result<serde_json::Value> {
    let (cutouts, migrated) = prepare_project_mattes(project, None, ranges)?;
    Ok(json!({ "cutouts": cutouts, "migrated": migrated }))
}

fn prepare_project_mattes(project: &Path, preflight: Option<MattePreflight<'_>>, ranges: &[(f64, f64)]) -> Result<(Vec<serde_json::Value>, usize)> {
    let (mut p, rev) = Project::load_revision(project)?;
    if let Some(check) = preflight {
        check(&p)?;
    }
    let migrated = bind_legacy_mattes(&mut p);
    let behind: Vec<_> = unprepared_behind_subject(&p).into_iter().map(str::to_owned).collect();
    if preflight.is_some() && (migrated > 0 || !behind.is_empty()) {
        eprintln!("preparing behind-subject mattes (skip with --no-mattes)");
    }
    let mut made = Vec::new();
    let mut staged = StagedMattes::new()?;
    for item in behind {
        made.extend(prepare_title_cutouts(&mut p, project, &item, ranges, &mut staged)?);
    }
    let files = staged.publish(project)?;
    if migrated > 0 || !made.is_empty() {
        keep_pending_after_commit(files, save(&p, project, "prepare behind-subject mattes", &rev))?;
    } else {
        files.keep();
    }
    Ok((made, migrated))
}

/// Cutouts for one behind-subject `item`: only where it overlaps a clip (and `ranges`, when given),
/// one Cutout track per source track, reused while the copies do not overlap.
pub(crate) fn prepare_title_cutouts(p: &mut Project, project: &Path, item: &str, ranges: &[(f64, f64)], staged: &mut StagedMattes) -> Result<Vec<serde_json::Value>> {
    let (ti, ii) = plastic_core::ops::find(p, item).context("behind-subject item")?;
    let title = &p.tracks[ti].items[ii];
    let z_index = title.z_index;
    let jobs = restrict_to_ranges(p, uncovered_cutouts(p, ti, title), ranges);
    let mut shared = BTreeMap::<String, Vec<String>>::new();
    let mut made = Vec::new();
    for (clip, start, end) in jobs {
        let (ti, _) = plastic_core::ops::find(p, item).context("behind-subject item")?;
        let (cti, cii) = plastic_core::ops::find(p, &clip).context("clip")?;
        let source = &p.tracks[cti].items[cii];
        let plastic_core::model::Content::Video { src_in, speed, .. } = &source.content else { unreachable!("cutout jobs are video clips") };
        let full = plastic_core::motion::source_span(*speed, *src_in, source.start, source.end, (source.start, source.end));
        let tl = trimmed_span(source, *speed, full, start, end);
        let source_track = p.tracks[cti].id.clone();
        let reuse = shared.get(&source_track).and_then(|ids| ids.iter().find(|id| {
            p.tracks.iter().find(|t| &t.id == *id).is_some_and(|t| t.items.iter().all(|o| o.end <= tl.0 || tl.1 <= o.start))
        })).cloned();
        let place = reuse.map_or(CutoutPlace::NewTrack(ti), CutoutPlace::Track);
        let (placed, track, matte, frames, _) = make_cutout(p, project, &clip, Some((start, end, z_index)), place, false, plastic_media::matte::MatteSubject::Person, staged)?;
        let ids = shared.entry(source_track).or_default();
        if !ids.contains(&track) { ids.push(track.clone()); }
        made.push(json!({ "for": item, "clip": clip, "cutout": placed, "track": track, "matte": matte, "frames": frames }));
    }
    Ok(made)
}

/// Keep only the parts of the source-clock `jobs` that fall inside the timeline `ranges` (all of them when empty).
fn restrict_to_ranges(p: &Project, jobs: Vec<(&str, Time, Time)>, ranges: &[(f64, f64)]) -> Vec<(String, Time, Time)> {
    if ranges.is_empty() {
        return jobs.into_iter().map(|(c, a, b)| (c.to_owned(), a, b)).collect();
    }
    let mut spans: Vec<(Time, Time)> = ranges.iter()
        .filter_map(|&(r0, r1)| Some((Time::try_from_secs(r0)?, Time::try_from_secs(r1)?)))
        .filter(|(r0, r1)| r0 < r1)
        .collect();
    spans.sort_unstable();
    let mut merged: Vec<(Time, Time)> = Vec::with_capacity(spans.len());
    for (r0, r1) in spans {
        if let Some(cur) = merged.last_mut().filter(|cur| r0 <= cur.1) {
            cur.1 = cur.1.max(r1);
        } else {
            merged.push((r0, r1));
        }
    }
    let mut out = Vec::new();
    for (clip, a, b) in jobs {
        let Some((ti, ii)) = plastic_core::ops::find(p, clip) else { continue };
        let item = &p.tracks[ti].items[ii];
        let plastic_core::model::Content::Video { src_in, speed, .. } = &item.content else { continue };
        for &(r0, r1) in &merged {
            let (w0, w1) = (item.start.max(r0), item.end.min(r1));
            if w0 >= w1 { continue; }
            let (lo, hi) = plastic_core::motion::source_span(*speed, *src_in, item.start, item.end, (w0, w1));
            let (lo, hi) = (lo.max(a), hi.min(b));
            if lo < hi { out.push((clip.to_owned(), lo, hi)); }
        }
    }
    out
}

fn discard_missing_bound_mattes(p: &mut Project, project: &Path) -> bool {
    let missing: std::collections::BTreeSet<_> = p.tracks.iter().flat_map(|track| &track.items)
        .filter_map(|item| item.bound_matte().map(|(_, matte)| &matte.media))
        .filter(|id| p.media_path(project, id).is_none_or(|path| !path.is_file()))
        .cloned().collect();
    for track in &mut p.tracks {
        track.items.retain(|item| item.bound_matte().is_none_or(|(_, matte)| !missing.contains(&matte.media)));
    }
    for id in &missing {
        // Do not delete the asset entry if a separate manual item still uses it.
        let _ = plastic_core::ops::remove_media(p, id);
    }
    !missing.is_empty()
}

fn prepare_caption_mattes(p: &mut Project, project: &Path, preset: &str) -> Result<(Vec<serde_json::Value>, PendingFiles)> {
    let mut made = Vec::new();
    if !behind_subject_preset(preset) {
        return Ok((made, PendingFiles::default()));
    }
    bind_legacy_mattes(p);
    let ti = p.tracks.iter().position(|t| t.kind == plastic_core::model::TrackKind::Caption)
        .context("caption track was not built")?;
    if !p.tracks[ti].visible {
        return Ok((made, PendingFiles::default()));
    }
    discard_missing_bound_mattes(p, project);
    let mut jobs = BTreeMap::<String, Vec<(Time, Time, String)>>::new();
    for title in &p.tracks[ti].items {
        for (clip, from, to) in uncovered_cutouts(p, ti, title) {
            jobs.entry(clip.to_owned()).or_default().push((from, to, title.id.clone()));
        }
    }
    // Add the slots top-to-bottom, in the same stacking order as their originals.
    let mut ordered = Vec::new();
    for (clip, spans) in jobs {
        let (source_track, item) = plastic_core::ops::find(p, &clip).context("caption underlay")?;
        let item = &p.tracks[source_track].items[item];
        ordered.push((item.z_index, source_track, item.start, item.end, clip, spans));
    }
    ordered.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1))
        .then_with(|| (b.2, b.3, &b.4).cmp(&(a.2, a.3, &a.4))));
    let mut planned = Vec::new();
    for (_, _, _, _, clip, mut spans) in ordered {
        spans.sort();
        let mut spans = spans.into_iter().peekable();
        while let Some((start, mut end, first)) = spans.next() {
            // Short pauses do not warrant a second Vision pass. A bound
            // cutout draws only while a behind-subject title is active.
            while spans.peek().is_some_and(|(next, ..)| next.0.saturating_sub(end.0) <= Time::from_millis(500).0) {
                end = end.max(spans.next().unwrap().1);
            }
            planned.push((clip.clone(), start, end, first));
        }
    }
    if !planned.is_empty() {
        let seconds: f64 = planned.iter().map(|(_, start, end, _)| (*end - *start).secs()).sum();
        eprintln!("preparing {} behind-subject matte range(s) over {seconds:.1} source seconds; Apple Vision can take a long time on long footage", planned.len());
    }
    let mut staged = StagedMattes::new()?;
    for (index, (clip, start, end, first)) in (ti..).zip(planned) {
        let (placed, track, matte, frames, _) = make_cutout(p, project, &clip, Some((start, end, 0.0)), CutoutPlace::NewTrack(index), false, plastic_media::matte::MatteSubject::Person, &mut staged)?;
        made.push(json!({ "for": first, "clip": clip, "cutout": placed, "track": track, "matte": matte, "frames": frames }));
    }
    Ok((made, staged.publish(project)?))
}

/// `voice --track` takes an audio track id or name; a name that matches nothing makes a new audio track.
fn narration_track(p: &mut plastic_core::model::Project, wanted: String, explicit: bool) -> Result<String> {
    use plastic_core::model::TrackKind;
    use plastic_core::ops::{Op, apply};
    let wanted = wanted.trim().to_owned();
    ensure!(!wanted.is_empty(), "--track must not be empty");
    let existing = p.tracks.iter().find(|t| t.kind == TrackKind::Audio && t.id == wanted)
        .or_else(|| p.tracks.iter().find(|t| t.kind == TrackKind::Audio && t.name.eq_ignore_ascii_case(&wanted)))
        .map(|t| t.id.clone());
    if let Some(id) = existing {
        return Ok(id);
    }
    if explicit && p.tracks.iter().any(|t| t.id == wanted && t.kind != TrackKind::Audio) {
        bail!("track {wanted} is not an audio track");
    }
    let raw: String = wanted.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    let trimmed = raw.trim_matches('-');
    let base = if trimmed.is_empty() { "narration".to_owned() } else { trimmed.to_owned() };
    let id = (1..).map(|n| if n == 1 { base.clone() } else { format!("{base}-{n}") })
        .find(|id| p.tracks.iter().all(|t| &t.id != id)).unwrap_or(base);
    apply(p, &Op::AddTrack { id: id.clone(), name: wanted, kind: TrackKind::Audio, index: usize::MAX })?;
    Ok(id)
}

/// The integrated level each ElevenLabs narration take is set to on the timeline.
const NARRATION_LUFS: f64 = -20.0;

fn narration_volume(level: &plastic_media::loudness::Loudness, mono: bool) -> u16 {
    if !level.integrated_lufs.is_finite()
        || !level.true_peak_dbtp.is_finite()
        || !level.max_volume_db.is_finite()
        || level.integrated_lufs <= -69.9
    {
        return 100;
    }
    let timeline_lufs = if mono { level.integrated_lufs + 10.0 * 2.0_f64.log10() } else { level.integrated_lufs };
    let target_vol = (100.0 * 10f64.powf((NARRATION_LUFS - timeline_lufs) / 20.0)).round();
    let ceiling_vol = (100.0 * 10f64.powf((-1.0 - level.true_peak_dbtp) / 20.0)).floor();
    target_vol.min(ceiling_vol).clamp(25.0, 200.0) as u16
}

fn voice_cmd(project: &Path, text: &str, at: f64, voice: Option<&str>, track: Option<String>, captions: bool, engine: &VoiceEngineArgs) -> Result<serde_json::Value> {
    use plastic_core::model::*;
    use plastic_core::ops::{Op, add_media, apply};
    if text.trim().is_empty() {
        bail!("nothing to say");
    }
    ensure!(at.is_finite() && at >= 0.0, "--at must be finite and nonnegative");
    let (mut p, rev) = Project::load_revision(project)?;
    let (wanted_track, explicit_track) = match track {
        Some(track) => (track, true),
        None => ("Narration".into(), false),
    };
    let track = narration_track(&mut p, wanted_track, explicit_track)?;
    let transcript_snapshot = plastic_core::history::read_sidecar(project, "transcript.json")?;
    let dir = project.join("media");
    let n = (1..).find(|n| !p.media.contains_key(&format!("voice-{n}"))).unwrap_or(1);
    let id = format!("voice-{n}");
    let work = TempDir::new()?;
    let generated = work.0.join(format!("{id}.wav"));
    // ElevenLabs aligns its own words exactly; Whisper stretches phrase ends, so use it only for `say`.
    let mut aligned = None;
    if engine.engine == VoiceEngine::Elevenlabs {
        let options = elevenlabs::Options { model: engine.model.clone(), speed: engine.speed, stability: engine.stability, style: engine.style };
        aligned = Some(elevenlabs::speak(text, voice, &options, p.canvas.sample_rate, &generated)?).filter(|w| !w.is_empty());
    } else {
        ensure!(engine.model.is_none() && engine.speed.is_none() && engine.stability.is_none() && engine.style.is_none(),
            "--model, --speed, --stability and --style need --engine elevenlabs");
        let mut cmd = std::process::Command::new("say");
        cmd.arg("-o").arg(&generated).arg(format!("--data-format=LEF32@{}", p.canvas.sample_rate));
        if let Some(v) = voice {
            cmd.args(["-v", v]);
        }
        let status = cmd.arg(text).status().context("run say")?;
        if !status.success() {
            bail!("say failed (check the voice name with `plastic voices`)");
        }
    }
    let duration = secs_to_time(plastic_media::probe::probe(&generated)?.duration);
    // ElevenLabs models deliver at levels several dB apart; bring each take to one narration level.
    let aligned_used = aligned.is_some();
    let gain = if engine.engine == VoiceEngine::Elevenlabs {
        let level = plastic_media::loudness::loudness(&generated, None)?;
        Gain { volume: narration_volume(&level, true), ..Gain::UNITY }
    } else {
        Gain::UNITY
    };
    let file = plastic_core::history::with_asset_write(project, || {
        std::fs::create_dir_all(&dir)?;
        let file = reserve_output(&dir, &format!("{id}.wav"))?;
        if let Err(error) = std::fs::copy(&generated, &file) {
            let _ = std::fs::remove_file(&file);
            return Err(error.into());
        }
        Ok(file)
    })?;
    let files = PendingFiles(vec![file.clone()]);
    let rel = file.strip_prefix(project)?.to_path_buf();
    add_media(&mut p, &id, Media { name: file.file_name().unwrap_or_default().to_string_lossy().into_owned(), path: rel, kind: MediaKind::Audio { duration } })?;
    let start = secs_to_time(at);
    let item = Item {
        id: id.clone(),
        name: text.chars().take(40).collect(),
        start,
        end: start + duration,
        content: Content::Audio { media: id.clone(), src_in: Time::ZERO, gain, speed: Default::default() },
        hidden: false,
        z_index: 0.0,
        unsupported: Default::default(),
    };
    apply(&mut p, &Op::Insert { track, item: Box::new(item) })?;
    let mut lines = 0;
    // The narration's words join the project transcript, anchored to this clip, so `search` and captions find them.
    let words = match aligned {
        Some(words) => words,
        // Without captions the words only help search, so a Mac that has no speech model yet still gets its narration.
        None if !captions && !plastic_media::whisper::model_path().is_file() => Vec::new(),
        None => plastic_media::whisper::transcribe(&generated, &plastic_media::whisper::model_path(), "en")?,
    };
    let mut heard = match transcript_snapshot.as_deref() {
        Some(bytes) => parse_transcript(bytes).context("parse existing transcript before voice append")?,
        None => Vec::new(),
    };
    heard.extend(words.iter().map(|w| Heard { text: w.text.clone(), start: at + w.start, end: at + w.end, media: Some(id.clone()), src: Some((w.start, w.end)), aligned: Vec::new() }));
    let transcript = serde_json::to_vec_pretty(&heard)?;
    if captions {
        let cap_track = match p.tracks.iter().find(|t| t.kind == TrackKind::Caption).map(|t| t.id.clone()) {
            Some(t) => t,
            None => {
                apply(&mut p, &Op::AddTrack { id: "captions".into(), name: "Captions".into(), kind: TrackKind::Caption, index: 0 })?;
                "captions".into()
            }
        };
        for g in plastic_media::whisper::group_captions(&words, 6, 0.5) {
            let ws = &words[g];
            let s0 = start + secs_to_time(ws[0].start);
            let s1 = (start + secs_to_time(ws[ws.len() - 1].end)).max(s0 + Time::from_millis(1));
            let item = Item {
                id: String::new(),
                name: format!("{id} caption"),
                start: s0,
                end: s1,
                content: Content::Caption {
                    text: ws.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" "),
                    style: CaptionStyle { preset: "classic".into(), position: Some(CaptionPosition::Bottom), transform: None, opacity: 1.0, segments: Vec::new(), highlight: "#FFD23F".into(), overrides: Default::default() },
                    words: ws.iter().map(|w| Word { text: w.text.clone(), start: start + secs_to_time(w.start) - s0, end: start + secs_to_time(w.end) - s0 }).collect(),
                },
                hidden: false,
                z_index: 0.0,
                unsupported: Default::default(),
            };
            apply(&mut p, &Op::Insert { track: cap_track.clone(), item: Box::new(item) })?;
            lines += 1;
        }
    }
    keep_pending_after_commit(
        files,
        plastic_core::history::save_with_history_and_sidecar_if_revision(
            &p, project, &format!("voice {id}"), &rev, "transcript.json", &transcript, transcript_snapshot.as_deref(),
        ),
    ).context("save voice project and transcript")?;
    Ok(json!({ "media": id, "seconds": duration.secs(), "caption_lines": lines, "volume": gain.volume,
        "word_timing": if aligned_used { "elevenlabs" } else { "whisper" } }))
}

struct AudioOccurrence {
    media: String,
    start: f64,
    end: f64,
    source: f64,
    rate: f64,
    gain: f32,
}

impl AudioOccurrence {
    fn from_segment(seg: &plastic_core::plan::AudioSeg, sr: u32) -> Self {
        let sr = f64::from(sr);
        Self {
            media: seg.media.clone(),
            start: seg.dst_start as f64 / sr, end: seg.dst_end as f64 / sr,
            source: seg.src_start as f64 / sr, rate: f64::from(seg.rate), gain: seg.gain,
        }
    }

    fn source_at(&self, at: f64) -> f64 {
        self.source + (at - self.start) * self.rate
    }

    fn timeline_at(&self, source: f64) -> f64 {
        self.start + (source - self.source) / self.rate
    }

    fn continues_into(&self, next: &Self, epsilon: f64) -> bool {
        (self.end - next.start).abs() < 1e-9 && next.end > self.end
            && (self.source_at(self.end) - next.source).abs() <= epsilon
    }
}

fn audible(p: &Project) -> Vec<AudioOccurrence> {
    plastic_core::plan::audio_clips_with_solo(p).iter()
        .map(|seg| AudioOccurrence::from_segment(seg, p.canvas.sample_rate)).collect()
}

fn anchor_word(items: &[AudioOccurrence], stems: &BTreeMap<&str, &str>, ids: &BTreeMap<&str, &str>, sr: u32, w: &plastic_media::whisper::SpokenWord) -> Heard {
    let a = items.iter().rev().filter(|i| i.start <= w.start && w.start < i.end)
        .max_by(|a, b| stems.contains_key(a.media.as_str()).cmp(&stems.contains_key(b.media.as_str()))
            .then(a.gain.total_cmp(&b.gain)));
    let same_source = |a: &str, b: &str| ids.get(a).copied().unwrap_or(a) == ids.get(b).copied().unwrap_or(b);
    let src = a.map(|first| {
        let mut last = first;
        while w.end > last.end {
            let Some(next) = items.iter().find(|next| same_source(&first.media, &next.media)
                && last.continues_into(next, 1.0 / f64::from(sr))) else { break };
            last = next;
        }
        let start = first.source_at(w.start);
        (start, last.source_at(w.end.min(last.end)).max(start))
    });
    let mut aligned = Vec::new();
    let media = a.map(|i| {
        if let Some(&source) = stems.get(i.media.as_str()) {
            aligned.push(i.media.clone());
            source.to_owned()
        } else {
            i.media.clone()
        }
    });
    Heard { text: w.text.clone(), start: w.start, end: w.end, media, src, aligned }
}

/// Follow the word across a continuous split, but stop where its source is cut.
fn word_end<'a>(items: &[&'a AudioOccurrence], source_end: f64, mut item: &'a AudioOccurrence, epsilon: f64) -> (f64, f64) {
    loop {
        if source_end <= item.source_at(item.end) + 1e-9 {
            return (item.timeline_at(source_end).clamp(item.start, item.end), item.end);
        }
        let next = items.iter().copied().find(|i| item.continues_into(i, epsilon));
        let Some(next) = next else { return (item.end, item.end) };
        item = next;
    }
}

type SourceClock = (usize, u64, i64);

struct ProjectedWord {
    word: plastic_media::whisper::SpokenWord,
    recorded: usize,
    clock: Option<SourceClock>,
    clip: Option<(f64, f64)>,
}

struct WordPiece {
    rate: f64,
    origin: f64,
    start: f64,
    end: f64,
    clip: (f64, f64),
}

/// The transcript in current timeline time; words whose source was cut away are dropped.
fn project_words(p: &Project, heard: &[Heard]) -> Vec<ProjectedWord> {
    use plastic_media::whisper::SpokenWord;
    let items = audible(p);
    let legacy = legacy_stem_sources_for(p, &["dialogue", "deecho", "compressed"]);
    let epsilon = 1.0 / f64::from(p.canvas.sample_rate);
    let fades = plastic_core::plan::audio_crossfades_with_solo(p);
    let removed: BTreeMap<_, _> = fades.iter().map(|fade|
        ((fade.at.sample_ceil(p.canvas.sample_rate), fade.cut.media.as_str()), &fade.cut)
    ).collect();
    let mut words = Vec::new();
    let mut sources = BTreeMap::new();
    for (recorded, h) in heard.iter().enumerate() {
        let (Some(media), Some(src)) = (&h.media, h.src) else {
            words.push(ProjectedWord {
                word: SpokenWord { text: h.text.clone(), start: h.start, end: h.end }, recorded, clock: None, clip: None,
            });
            continue;
        };
        let source = *sources.entry(media).or_insert(recorded);
        let projection = |piece: WordPiece| ProjectedWord {
            word: SpokenWord { text: h.text.clone(), start: piece.start, end: piece.end }, recorded,
            clock: Some((source, piece.rate.to_bits(), ((piece.origin - src.0 / piece.rate) * 1e9).round() as i64)),
            clip: Some(piece.clip),
        };
        let matching: Vec<_> = items.iter().filter(|i| i.media == *media || h.aligned.contains(&i.media)
            || legacy.get(i.media.as_str()) == Some(&media.as_str())).collect();
        let mut projected = Vec::new();
        for &item in &matching {
            let trimmed_filler = [item.start, item.end].into_iter().any(|edge| {
                let sample = (edge * f64::from(p.canvas.sample_rate)).round() as u64;
                removed.get(&(sample, item.media.as_str())).is_some_and(|cut| {
                    let center = (src.0 + src.1) * 0.5;
                    let tokens: Vec<_> = h.text.split_whitespace().collect();
                    cut.from <= center && center <= cut.to && !tokens.is_empty()
                        && cut.words.windows(tokens.len()).any(|words|
                            words.iter().map(String::as_str).eq(tokens.iter().copied()))
                })
            });
            if trimmed_filler { continue; }
            let origin = item.timeline_at(src.0);
            let start = origin.max(item.start);
            if start >= item.end || (src.0 < item.source && (src.1 <= item.source
                || matching.iter().any(|prev| src.0 < prev.source_at(prev.end) && prev.continues_into(item, epsilon))))
            {
                continue;
            }
            let (end, clip_end) = word_end(&matching, src.1, item, epsilon);
            projected.push(WordPiece { rate: item.rate, origin, start, end: end.max(start), clip: (item.start, clip_end) });
        }
        projected.sort_by(|a, b| a.rate.total_cmp(&b.rate).then_with(|| a.origin.total_cmp(&b.origin)).then_with(|| a.start.total_cmp(&b.start)));
        let mut projected = projected.into_iter();
        let mut pieces = Vec::new();
        if let Some(mut piece) = projected.next() {
            for next in projected {
                if next.rate == piece.rate && (next.origin - piece.origin).abs() < 1e-9 && next.start <= piece.end {
                    piece.end = piece.end.max(next.end);
                    piece.clip = (piece.clip.0.min(next.clip.0), piece.clip.1.max(next.clip.1));
                } else {
                    pieces.push(piece);
                    piece = next;
                }
            }
            pieces.push(piece);
        }
        words.extend(transcription::prefer_largest_word_fragments(pieces, epsilon).into_iter().map(projection));
    }
    words.sort_by(|a, b| a.word.start.total_cmp(&b.word.start).then_with(|| a.word.end.total_cmp(&b.word.end)));
    words
}

fn flatten_words(projected: Vec<ProjectedWord>) -> Vec<plastic_media::whisper::SpokenWord> {
    let mut words: Vec<_> = projected.into_iter().map(|p| p.word).collect();
    words.dedup_by(|a, b| a.text == b.text && (a.start - b.start).abs() < 1e-9 && (a.end - b.end).abs() < 1e-9);
    words
}

fn current_words(p: &Project, heard: &[Heard]) -> Vec<plastic_media::whisper::SpokenWord> {
    flatten_words(project_words(p, heard))
}

/// RGBA of a reference: a project media id or name, or an image or video path (a video gives its middle frame).
fn still_of(p: &Project, dir: &Path, r: &str) -> Result<(u32, u32, Vec<u8>)> {
    let path = match p.media.get(r).or_else(|| p.media.values().find(|m| m.name == r)) {
        Some(m) => {
            let id = p.media.iter().find(|(_, x)| std::ptr::eq(*x, m)).map(|(k, _)| k.clone()).unwrap_or_default();
            p.media_path(dir, &id).with_context(|| format!("media {r} has no file"))?
        }
        None => PathBuf::from(shellexpand_home(r)),
    };
    let info = plastic_media::probe::probe(&path).with_context(|| format!("read reference {}", path.display()))?;
    let v = info.video.with_context(|| format!("{} has no picture", path.display()))?;
    let (w, h) = if v.width > 640 { (640, (u64::from(v.height) * 640 / u64::from(v.width.max(1))).max(1) as u32) } else { (v.width, v.height) };
    // Stills report a frame-long duration; only seek into real videos.
    let mid = if info.duration > 1.0 { info.duration / 2.0 } else { 0.0 };
    let mut cmd = std::process::Command::new("ffmpeg");
    cmd.args(["-nostdin", "-v", "error"]);
    // Even `-ss 0` makes the image demuxer return nothing for a still.
    if mid > 0.0 {
        cmd.args(["-ss", &format!("{mid:.3}")]);
    }
    let out = cmd
        .arg("-i")
        .arg(&path)
        .args(["-frames:v", "1", "-vf", &format!("scale={w}:{h}"), "-f", "rawvideo", "-pix_fmt", "rgba", "pipe:1"])
        .output()
        .context("run ffmpeg for the reference")?;
    if !out.status.success() || out.stdout.len() != (w * h * 4) as usize {
        bail!("could not decode reference {}: {}", path.display(), String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok((w, h, out.stdout))
}

fn shellexpand_home(s: &str) -> String {
    match (s.strip_prefix("~/"), std::env::var("HOME")) {
        (Some(rest), Ok(home)) => format!("{home}/{rest}"),
        _ => s.to_string(),
    }
}

/// A new empty file `dir/name`, or `dir/<stem>-2.<ext>` and so on when that name is taken.
fn reserve_output(dir: &Path, name: &str) -> Result<PathBuf> {
    let name = Path::new(name);
    let stem = name.file_stem().unwrap_or(name.as_os_str()).to_string_lossy();
    let ext = name.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    for n in 1u32.. {
        let path = dir.join(if n == 1 { format!("{stem}{ext}") } else { format!("{stem}-{n}{ext}") });
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(_) => return Ok(path),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e).with_context(|| format!("create {}", path.display())),
        }
    }
    bail!("no free file name for {stem}{ext} in {}", dir.display())
}

fn package_cmd(project: &Path, out: &Path) -> Result<serde_json::Value> {
    library::package(project, out)
}

fn grade_cmd(project: &Path, item: &str, reference: &str, at: Option<f64>, strength: f32, dry_run: bool) -> Result<serde_json::Value> {
    use plastic_core::model::Content;
    if !(0.0..=1.0).contains(&strength) {
        bail!("--strength must be between 0 and 1");
    }
    let (mut p, rev) = Project::load_revision(project)?;
    let (ti, ii) = plastic_core::ops::find(&p, item).with_context(|| format!("no item {item}"))?;
    let it = &p.tracks[ti].items[ii];
    // Measure at --at, or across a quarter, the middle and three quarters of the item, so one frame does not decide the grade.
    let times: Vec<f64> = match at {
        Some(t) => vec![t],
        None => [0.25, 0.5, 0.75].iter().map(|f| it.start.secs() + (it.end.secs() - it.start.secs()) * f).collect(),
    };
    if times.iter().any(|t| *t < it.start.secs() || *t >= it.end.secs()) {
        bail!("--at {:?} is outside {item}", at);
    }
    let adjustment = matches!(it.content, Content::Adjustment { .. });
    let original_sliders = match &it.content {
        Content::Video { look, .. } | Content::Image { look, .. } => look.color.sliders.clone(),
        Content::Adjustment { grade, .. } => grade.sliders.clone(),
        _ => bail!("{item} has no colour to grade (video, image or adjustment only)"),
    }.unwrap_or_default();
    if strength == 0.0 {
        return Ok(json!({
            "item": item, "measured_at": times,
            "measured": if adjustment { "composite beneath the adjustment" } else { "the clip alone" },
            "sliders": original_sliders, "distance_before": null, "distance_after": null, "applied": false,
        }));
    }
    let (rw, rh, rpx) = still_of(&p, project, reference)?;
    let target = plastic_core::grade::measure(&rpx, rw, rh);
    // Like the reference editor: a clip is measured on its own; an adjustment on the composite of everything beneath it (overlays on
    // tracks above it, and captions, are hidden). Both without the item's own sliders, which is what gets fitted.
    let mut alone = p.clone();
    for (tj, t) in alone.tracks.iter_mut().enumerate() {
        for (ij, i) in t.items.iter_mut().enumerate() {
            let keep = (tj, ij) == (ti, ii) || if adjustment { tj > ti && !matches!(i.content, Content::Caption { .. }) } else { matches!(i.content, Content::Adjustment { .. }) };
            i.hidden |= !keep;
        }
    }
    let p_alone = alone.clone();
    let mut bare = alone;
    match &mut bare.tracks[ti].items[ii].content {
        Content::Video { look, .. } | Content::Image { look, .. } => look.color.sliders = None,
        Content::Adjustment { grade, .. } => grade.sliders = None,
        _ => bail!("{item} has no colour to grade (video, image or adjustment only)"),
    }
    let frames: Vec<u64> = times.iter().map(|t| frame_at_seconds(*t, p.canvas.fps)).collect::<Result<_>>()?;
    // The sampled frames stacked into one tall image: every statistic covers all of them.
    let render = |proj: &Project| -> Result<Vec<u8>> {
        let mut f = Frames::new(std::sync::Arc::new(proj.clone()), project, proj.canvas.width, proj.canvas.height)?;
        let mut all = Vec::new();
        for &k in &frames {
            prerender_code(&mut f, k..k + 1, &repo_root(), 1, &plastic_media::cancel::Cancel::new())?;
            all.extend_from_slice(f.render(k)?);
        }
        Ok(all)
    };
    let (w, h) = (p.canvas.width, p.canvas.height * frames.len() as u32);
    let before_px = render(&p_alone)?;
    let bare_px = render(&bare)?;
    let fitted = plastic_core::grade::match_sliders(&bare_px, w, h, &target);
    let s = original_sliders.lerp_to(&fitted, strength);
    let mut graded = bare;
    match &mut graded.tracks[ti].items[ii].content {
        Content::Video { look, .. } | Content::Image { look, .. } => look.color.sliders = Some(s.clone()),
        Content::Adjustment { grade, .. } => grade.sliders = Some(s.clone()),
        _ => unreachable!(),
    }
    let after_px = render(&graded)?;
    let dist = |px: &[u8]| plastic_core::grade::distance(&plastic_core::grade::measure(px, w, h), &target);
    let (before, after) = (dist(&before_px), dist(&after_px));
    if !dry_run {
        let (start, end) = (p.tracks[ti].items[ii].start, p.tracks[ti].items[ii].end);
        let source = match &p.tracks[ti].items[ii].content {
            Content::Video { media, .. } => Some(media.clone()),
            _ => None,
        };
        match &mut p.tracks[ti].items[ii].content {
            Content::Video { look, .. } | Content::Image { look, .. } => look.color.sliders = Some(s.clone()),
            Content::Adjustment { grade, .. } => grade.sliders = Some(s.clone()),
            _ => unreachable!(),
        }
        // Cutout copies of this clip (same media, overlapping, with a matte) get the same grade so the person matches.
        for i in p.tracks.iter_mut().flat_map(|t| t.items.iter_mut()).filter(|i| i.start < end && i.end > start) {
            if let Content::Video { media, look, .. } = &mut i.content
                && look.matte.is_some()
                && source.as_ref() == Some(media)
            {
                let from = look.color.sliders.clone().unwrap_or_default();
                look.color.sliders = Some(from.lerp_to(&fitted, strength));
            }
        }
        save(&p, project, &format!("grade {item}"), &rev)?;
    }
    Ok(json!({ "item": item, "measured_at": times, "measured": if adjustment { "composite beneath the adjustment" } else { "the clip alone" }, "sliders": s, "distance_before": before, "distance_after": after, "applied": !dry_run }))
}

fn behind_subject_preset(preset: &str) -> bool {
    let preset = preset.strip_suffix("-v2").unwrap_or(preset);
    matches!(preset, "behind-subject" | "landmark" | "margin-type" | "poster-stack"
        | "soft-script" | "chrome-italic" | "scrapbook-cutout" | "marker-circle" | "neo-brutal" | "hero-world-wall")
}

/// Replaces the caption track with lines of at most `per_line` words in `preset`.
fn set_captions(p: &mut Project, words: &[plastic_media::whisper::SpokenWord], per_line: usize, preset: &str) -> Result<usize> {
    use plastic_core::model::*;
    if per_line == 0 {
        bail!("--words must be at least 1");
    }
    if !plastic_render::caption::preset_ids().contains(&preset) {
        bail!("unknown caption preset {preset}; one of: {}", plastic_render::caption::preset_ids().join(", "));
    }
    let replaced_caption_track = p.tracks.iter().find(|track| track.kind == TrackKind::Caption).map(|track| track.id.as_str());
    let mut used_ids: std::collections::BTreeSet<String> = p.tracks.iter()
        .filter(|track| Some(track.id.as_str()) != replaced_caption_track)
        .flat_map(|track| track.items.iter().map(|item| item.id.clone()))
        .collect();
    let mut next_id = 0usize;
    let mut composition = std::collections::BTreeMap::new();
    if behind_subject_preset(preset) {
        composition.insert("captionComposition".into(), json!({ "mode": "behind-subject", "fallback": "front" }));
    }
    let items: Vec<Item> = plastic_media::whisper::group_captions(words, per_line, 0.5)
        .into_iter()
        .map(|g| {
            let ws = &words[g];
            let start = secs_to_time(ws[0].start);
            let end = secs_to_time(ws.iter().map(|w| w.end).fold(ws[0].start, f64::max)).max(start + Time::from_millis(1));
            let id = loop {
                let candidate = format!("cap{next_id}");
                next_id += 1;
                if used_ids.insert(candidate.clone()) { break candidate; }
            };
            Item {
                id,
                name: String::new(),
                start,
                end,
                content: Content::Caption {
                    text: ws.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" "),
                    // No explicit position or highlight: the preset's own placement and colours apply.
                    style: CaptionStyle { preset: preset.into(), position: None, highlight: String::new(), overrides: Default::default(), transform: None, opacity: 1.0, segments: Default::default() },
                    words: with_length(ws.iter().map(|w| Word { text: w.text.clone(), start: secs_to_time(w.start) - start, end: secs_to_time(w.end) - start }).collect(), end - start),
                },
                unsupported: composition.clone(),
                hidden: false,
                z_index: 0.0,
            }
        })
        .collect();
    let lines = items.len();
    match p.tracks.iter_mut().find(|t| t.kind == TrackKind::Caption) {
        Some(t) => t.items = items,
        None => p.tracks.insert(0, Track { unsupported: Default::default(), id: "captions".into(), name: "Captions".into(), kind: TrackKind::Caption, visible: true, muted: false, items, locked: Default::default(), solo: Default::default(), }),
    }
    Ok(lines)
}

/// Speech recognition gives some words no length. Those would never light up, so each takes half of the word beside it.
fn with_length(mut words: Vec<plastic_core::model::Word>, len: Time) -> Vec<plastic_core::model::Word> {
    let half = |w: &plastic_core::model::Word| Time(w.start.0 + (w.end.0 - w.start.0) / 2);
    for i in 0..words.len() {
        let at = words[i].start;
        if words[i].end > at { continue; }
        if i > 0 && words[i - 1].end == at && words[i - 1].start < at {
            let middle = half(&words[i - 1]);
            words[i - 1].end = middle;
            words[i].start = middle;
        } else if words.get(i + 1).is_some_and(|next| next.start == at && next.end > at) {
            let middle = half(&words[i + 1]);
            words[i + 1].start = middle;
            words[i].end = middle;
        } else {
            words[i].end = words.get(i + 1).map_or(len, |next| next.start).max(at);
        }
    }
    words
}

/// Word timings already on the timeline: imported or generated caption items.
fn caption_words(p: &Project) -> Vec<plastic_media::whisper::SpokenWord> {
    use plastic_core::model::{Content, TrackKind};
    let mut out: Vec<_> = p
        .tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Caption)
        .flat_map(|t| &t.items)
        .filter(|i| !i.hidden)
        .flat_map(|i| match &i.content {
            Content::Caption { words, .. } => words
                .iter()
                .map(|w| plastic_media::whisper::SpokenWord { text: w.text.clone(), start: (i.start + w.start).secs(), end: (i.start + w.end).secs() })
                .collect::<Vec<_>>(),
            _ => Vec::new(),
        })
        .collect();
    out.sort_by(|a, b| a.start.total_cmp(&b.start));
    out
}

/// The words to search, caption or export: the saved transcript in current timeline time. Without one (e.g. a reference-editor
/// import) the captions' own word timings stand in for it.
fn spoken_words(p: &Project, project: &Path) -> Result<Vec<plastic_media::whisper::SpokenWord>> {
    read_projected_words(p, project).map(flatten_words)
}

fn read_projected_words(p: &Project, project: &Path) -> Result<Vec<ProjectedWord>> {
    match read_transcript(project) {
        Ok(heard) => Ok(resolve_transcript(p, project, heard)),
        Err(e) => match caption_words(p) {
            w if w.is_empty() => Err(e),
            w => Ok(w.into_iter().enumerate().map(|(recorded, word)| ProjectedWord { word, recorded, clock: None, clip: None }).collect()),
        },
    }
}

fn resolve_transcript(p: &Project, project: &Path, mut heard: Vec<Heard>) -> Vec<ProjectedWord> {
    plastic_core::history::recover_legacy_stem_links(project, p, &mut heard);
    project_words(p, &heard)
}

/// Projects transcript words onto clips that may hold speech, matching `verify`'s retake/fragment checks.
fn resolve_speech_transcript(p: &Project, project: &Path, heard: Vec<Heard>) -> Vec<ProjectedWord> {
    resolve_transcript(&speech_only(p), project, heard)
}

/// The project with its music and effects hidden. The recognizer hears words in them, which nobody said.
fn speech_only(p: &Project) -> Project {
    let mut speech = p.clone();
    for (ti, track) in speech.tracks.iter_mut().enumerate() {
        for item in &mut track.items {
            item.hidden |= item.content.sound().is_some_and(|(media, ..)| !joins::item_may_hold_speech(p, ti, item, media));
        }
    }
    speech
}

/// The speech, or everything when a project has nothing else, for example only a song.
fn speech_or_all(p: &Project) -> Project {
    let speech = speech_only(p);
    if plastic_core::plan::audio_clips_with_solo(&speech).is_empty() { p.clone() } else { speech }
}

fn phrase_hits(words: &[ProjectedWord], phrase: &str) -> Result<Vec<serde_json::Value>> {
    let norm = |w: &str| w.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    let want: Vec<_> = phrase.split_whitespace().map(norm).filter(|w| !w.is_empty()).collect();
    if want.is_empty() { bail!("empty phrase"); }
    let tokens: Vec<_> = words.iter().map(|w| norm(&w.word.text)).collect();
    let mut clocks = BTreeMap::<_, Vec<_>>::new();
    if want.len() > 1 {
        for (i, word) in words.iter().enumerate() {
            if let Some(clock) = word.clock {
                clocks.entry(clock).or_default().push(i);
            }
        }
    }
    let mut hits = Vec::new();
    let mut starts = vec![false; words.len()];
    let indices: Vec<_> = (0..words.len()).collect();
    for sequence in clocks.values().chain(std::iter::once(&indices)) {
        for window in sequence.windows(want.len()) {
            let first = window[0];
            if starts[first] || !window.iter().zip(&want).all(|(&i, token)| tokens[i] == *token) {
                continue;
            }
            if window.windows(2).any(|pair| {
                let (a, b) = (&words[pair[0]], &words[pair[1]]);
                parallel_copy(a, b)
                    || words[pair[0] + 1..pair[1]].iter().any(|w| !parallel_copy(a, w) && !parallel_copy(b, w))
            }) {
                continue;
            }
            starts[first] = true;
            let start = words[first].word.start;
            let end = window.iter().map(|&i| words[i].word.end).fold(start, f64::max);
            let text = window.iter().map(|&i| words[i].word.text.as_str()).collect::<Vec<_>>().join(" ");
            hits.push((start, end, text));
        }
    }
    hits.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.total_cmp(&b.1)).then_with(|| a.2.cmp(&b.2)));
    hits.dedup();
    Ok(hits.into_iter().map(|(start, end, text)| json!({ "start": start, "end": end, "text": text })).collect())
}

fn parallel_copy(a: &ProjectedWord, b: &ProjectedWord) -> bool {
    match (a.clock, b.clock, a.clip, b.clip) {
        (Some(ac), Some(bc), Some(at), Some(bt)) => ac.0 == bc.0 && ac != bc && at.0 < bt.1 && bt.0 < at.1,
        _ => false,
    }
}

fn read_transcript(project: &Path) -> Result<Vec<Heard>> {
    let text = plastic_core::history::read_sidecar(project, "transcript.json")?
        .context("no transcript: run `plastic transcribe` first")?;
    parse_transcript(&text)
}

fn parse_transcript(bytes: &[u8]) -> Result<Vec<Heard>> {
    serde_json::from_slice(bytes).context("parse transcript")
}

fn probe_media_kind(path: &Path) -> Result<plastic_core::model::MediaKind> {
    use plastic_core::model::MediaKind;
    use plastic_media::probe::ProbeKind;
    let info = plastic_media::probe::probe(path)?;
    let duration = secs_to_time(info.duration);
    Ok(match (info.kind, &info.video) {
        (ProbeKind::Image, Some(v)) => MediaKind::Image { width: v.width, height: v.height },
        (ProbeKind::Video, Some(v)) => MediaKind::Video {
            width: v.width, height: v.height, duration, has_audio: info.audio.is_some(),
        },
        (ProbeKind::Audio, _) => MediaKind::Audio { duration },
        _ => bail!("{} has no audio or video", path.display()),
    })
}

fn repo_root() -> PathBuf {
    plastic_media::code::runtime_root()
}

fn executable() -> Result<PathBuf> {
    Ok(std::env::current_exe()?.canonicalize()?)
}

const EXPORT_RATE_OVERRIDES: [u32; 5] = [24, 25, 30, 50, 60];

fn export_defaults(args: &mut agent_cli::ExportArgs) -> Result<()> {
    let preset = args.res.is_none() && args.size.is_none();
    let implicit_fps = args.fps.is_none();
    if !preset && !implicit_fps { return Ok(()); }
    let canvas = Project::load(&args.project)?.canvas;
    if preset {
        let (width, height) = (u64::from(canvas.width), u64::from(canvas.height));
        let size = [(16, 9, 1920, 1080), (9, 16, 1080, 1920), (4, 3, 1280, 960),
            (3, 4, 960, 1280), (1, 1, 1080, 1080), (4, 5, 1080, 1350)]
            .into_iter()
            .find(|&(w, h, _, _)| width * h == height * w);
        if let Some((_, _, w, h)) = size {
            args.size = Some(format!("{w}x{h}"));
        }
    }
    if implicit_fps {
        if canvas.fps != 30 {
            let keep_rate = if EXPORT_RATE_OVERRIDES.contains(&canvas.fps) {
                format!("Pass --fps {} to keep the project frame rate.", canvas.fps)
            } else {
                "Use plastic render to keep the project frame rate.".into()
            };
            eprintln!("warning: the project is {} fps; bare CLI export uses 30 fps. {keep_rate}", canvas.fps);
        }
        args.fps = Some(30);
    }
    Ok(())
}

struct RenderDiary {
    start: std::time::Instant,
    phase_start: std::time::Instant,
    phase: &'static str,
}

impl RenderDiary {
    fn new() -> Self {
        let start = std::time::Instant::now();
        Self { start, phase_start: start, phase: "prepare" }
    }

    fn switch(&mut self, phase: &'static str) {
        if self.phase != phase {
            self.record_phase();
            self.phase = phase;
            self.phase_start = std::time::Instant::now();
        }
    }

    fn record_phase(&self) {
        eprintln!("{}", json!({"event": "export.phase", "phase": self.phase,
            "elapsed_ms": self.phase_start.elapsed().as_millis() as u64}));
    }

    fn finish(&self, result: &Result<serde_json::Value>) {
        self.record_phase();
        eprintln!("{}", json!({"event": "export.render.finish",
            "outcome": if result.is_ok() { "succeeded" } else { "failed" },
            "elapsed_ms": self.start.elapsed().as_millis() as u64,
            "error": result.as_ref().err().map(|error| format!("{error:#}"))}));
    }
}

const MCP_WORKER_ARG: &str = "--mcp-tool-worker";

fn parse_cli(args: Vec<std::ffi::OsString>) -> Result<Cli> {
    let mut selected_root = None;
    if args.iter().skip(1).any(|arg| {
        let arg = arg.as_encoded_bytes();
        arg == b"--root" || arg.starts_with(b"--root=")
    }) {
        let raw = library::with_unresolved_projects(|| Cli::try_parse_from(&args))
            .unwrap_or_else(|error| error.exit());
        if let Some(root) = raw.root {
            let root = library::absolute_root(&root)?;
            if std::env::var_os("PLASTIC_LIBRARY").as_deref() != Some(root.as_os_str()) {
                use std::os::unix::process::CommandExt as _;
                // Set the root before name resolution and before spawning children.
                let error = std::process::Command::new(std::env::current_exe()?)
                    .args(&args[1..])
                    .env("PLASTIC_LIBRARY", root)
                    .exec();
                return Err(error).context("restart plastic with the selected library root");
            }
            selected_root = Some(root);
        }
    }
    let mut cli = Cli::parse_from(args);
    // The two list commands also accept their original local --root flag.
    match &mut cli.cmd {
        Cmd::Projects { root } | Cmd::Project { cmd: agent_cli::ProjectCmd::List { root } } => {
            *root = selected_root;
        }
        _ => {}
    }
    Ok(cli)
}

fn look_without_missing_mattes(p: &mut Project, dir: &Path, frames: &[u64]) -> Vec<serde_json::Value> {
    let mut missing = Vec::new();
    for item in p.tracks.iter().flat_map(|track| &track.items) {
        let Some((binding, matte)) = item.bound_matte() else { continue };
        let Some(path) = p.media_path(dir, &matte.media) else { continue };
        if path.metadata().is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) {
            missing.push((&item.id, binding, matte, path));
        }
    }
    if missing.is_empty() { return Vec::new(); }
    // A bound cutout is an extra layer above the caption. Drop that layer, not
    // its mask alone, or the duplicate unmasked video would cover the caption.
    let original = &*p;
    let used = frames.iter().flat_map(|&frame| plastic_core::plan::plan_frame(original, frame))
        .filter_map(|layer| layer.matte.map(std::ptr::from_ref))
        .collect::<std::collections::HashSet<_>>();
    let mut fallbacks = Vec::new();
    let skipped = missing.into_iter().map(|(id, binding, matte, path)| {
        if used.contains(&std::ptr::from_ref(matte)) {
            eprintln!("look: missing bound matte {} for {}; using the caption fallback", path.display(), binding.clip);
            fallbacks.push(json!({ "cutout": id, "clip": binding.clip, "media": matte.media, "path": path }));
        }
        id.clone()
    }).collect::<std::collections::BTreeSet<_>>();
    for track in &mut p.tracks {
        track.items.retain(|item| !skipped.contains(&item.id));
    }
    fallbacks
}

fn main() -> Result<()> {
    #[cfg(target_os = "macos")]
    plastic_media::process::prepare_bundle_tool_path()?;
    let mut args = std::env::args_os();
    let program = args.next().context("missing executable name")?;
    if Path::new(&program).file_name().is_some_and(|name| name == "ffmpeg")
        && std::env::var_os("PLASTIC_IMPORT_PROXY_JOB").is_some()
    {
        return media_tools::proxy_ffmpeg(args);
    }
    let first = args.next();
    let mode = first.as_deref().and_then(std::ffi::OsStr::to_str);
    let transcribe_worker = mode == Some("--transcribe-worker");
    let transcribe_supervised = mode == Some("--transcribe-supervised");
    let stabilize_worker = mode == Some("--stabilize-worker");
    if let Some(worker) = mode {
        let run_worker: Option<fn(&Path) -> Result<()>> = match worker {
            MCP_WORKER_ARG => Some(mcp::worker),
            "--job-worker" => Some(jobs::worker),
            "--job-render" => Some(jobs::render_worker),
            "--media-proxy-worker" => Some(media_tools::proxy_worker),
            _ => None,
        };
        if let Some(run_worker) = run_worker {
            let input = args.next().context("missing worker request path")?;
            return run_worker(Path::new(&input));
        }
    }
    if transcribe_worker || stabilize_worker {
        mcp_worker::watch_parent_lease()?;
    }
    let cli = if transcribe_worker || transcribe_supervised || stabilize_worker {
        // The supervisor starts these internal modes with the library environment inherited.
        Cli::parse_from(std::iter::once(program).chain(args))
    } else {
        parse_cli(std::iter::once(program).chain(first).chain(args).collect())?
    };
    // The editor supervisor already owns the process group. A nested Ctrl-C
    // worker would leave Whisper helpers outside the group it reaps.
    ensure!(!transcribe_supervised || matches!(&cli.cmd, Cmd::Transcribe { .. }), "editor transcription mode requires transcribe");
    ensure!(!stabilize_worker || matches!(&cli.cmd, Cmd::Media { cmd: MediaCmd::Stabilize { .. } }), "stabilization worker requires media stabilize");
    if !transcribe_worker && !transcribe_supervised && !stabilize_worker
        && matches!(&cli.cmd, Cmd::Transcribe { .. } | Cmd::Audio { cmd: AudioCmd::Transcribe(_) })
    {
        let status = interruptible::transcribe()?;
        if status == 0 { return Ok(()); }
        std::process::exit(status);
    }
    if !stabilize_worker && matches!(&cli.cmd, Cmd::Media { cmd: MediaCmd::Stabilize { .. } }) {
        let status = interruptible::stabilize()?;
        if status == 0 { return Ok(()); }
        std::process::exit(status);
    }
    if !cli.json && let Cmd::Docs { topic } = &cli.cmd {
        print!("{}", docs::get(topic.as_deref())?);
        return Ok(());
    }
    let plain = if cli.json { None } else {
        match &cli.cmd {
            Cmd::Audio { cmd: AudioCmd::Transcribe(args) } if args.format != "json" => Some("text"),
            Cmd::Audio { cmd: AudioCmd::Captions(args) } if !args.apply => Some("source"),
            Cmd::Source { cmd: SourceCmd::Print { tsx, from, lines, filter, .. } }
                if *tsx || from.is_some() || lines.is_some() || filter.active() => Some("source"),
            _ => None,
        }
    };
    let out = match cli.cmd {
        Cmd::Remote { cmd } => {
            remote_cmd::run(cmd, cli.json)?;
            serde_json::Value::Null
        }
        cmd @ Cmd::Media { cmd: MediaCmd::Ls { .. } } if !cli.json => {
            print!("{}", media_inspect::format_list(&run(cmd)?));
            return Ok(());
        }
        Cmd::Media { cmd: MediaCmd::AddCli(args) } if args.no_wait => {
            use std::io::Write as _;
            let out = media_tools::add_with_output(args, |result| {
                let mut stdout = std::io::stdout().lock();
                if cli.json { serde_json::to_writer(&mut stdout, result)?; }
                else { serde_json::to_writer_pretty(&mut stdout, result)?; }
                writeln!(stdout)?;
                stdout.flush()?;
                Ok(())
            })?;
            if out["ok"] == false { std::process::exit(1); }
            return Ok(());
        }
        cmd => match run(cmd) {
            Err(error) if error.is::<project_sleep::Unavailable>() => {
                eprintln!("{error}");
                std::process::exit(3);
            }
            result => result?,
        },
    };
    if let Some(text) = plain.and_then(|key| out[key].as_str()) {
        print!("{text}");
        return Ok(());
    }
    // Commands that print their own output (source print --tsx) return null.
    if out.is_null() {
        return Ok(());
    }
    if cli.json {
        println!("{}", serde_json::to_string(&out)?);
    } else {
        println!("{}", serde_json::to_string_pretty(&out)?);
    }
    // A check that found errors (verify, source check) exits 1 so scripts and agents can stop on it.
    if out.get("ok") == Some(&serde_json::Value::Bool(false)) {
        std::process::exit(1);
    }
    Ok(())
}

fn check_import_destination(bundle: &Path, out: &Path) -> Result<()> {
    use std::os::unix::fs::MetadataExt;

    let source = bundle.metadata().with_context(|| format!("inspect {}", bundle.display()))?;
    let out = std::path::absolute(out)?;
    for ancestor in out.ancestors() {
        let existing = match ancestor.canonicalize() {
            Ok(path) => path,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e).with_context(|| format!("resolve {}", ancestor.display())),
        };
        // Never create missing directories along a path that backtracks through them.
        anyhow::ensure!(
            !out.strip_prefix(ancestor)?.components().any(|c| c == std::path::Component::ParentDir),
            "import destination cannot traverse a missing directory"
        );
        for path in existing.ancestors() {
            let meta = path.metadata().with_context(|| format!("inspect {}", path.display()))?;
            anyhow::ensure!(
                (meta.dev(), meta.ino()) != (source.dev(), source.ino()),
                "import destination cannot be inside the source bundle"
            );
        }
        return Ok(());
    }
    bail!("no existing parent for import destination {}", out.display())
}

fn run(cmd: Cmd) -> Result<serde_json::Value> {
    match cmd {
        Cmd::Import { bundle, out } => {
            let report = plastic_core::bundle::import_bundle(&bundle)?;
            check_import_destination(&bundle, &out)?;
            graphic_gate::require_clean(None, &report.project, &out, "not imported")?;
            if let Some(parent) = out.parent().filter(|p| !p.as_os_str().is_empty()) {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::create_dir(&out).with_context(|| format!("create new bundle {}", out.display()))?;
            let pending = TempDir(out.clone());
            plastic_core::bundle::copy_recipe(&bundle, &out)?;
            report.project.save_new(&out)?;
            pending.keep();
            let p = &report.project;
            Ok(json!({
                "project": out,
                "items": p.item_count(),
                "tracks": p.tracks.len(),
                "media": p.media.len(),
                "unsupported": p.unsupported_count(),
                "duration": p.duration().secs(),
                "warnings": report.warnings,
            }))
        }
        Cmd::Probe { file } => {
            let p = plastic_media::probe::probe(&file)?;
            // Attached cover art is not a video stream a caller can play.
            let video = p.video.as_ref().filter(|_| p.kind != plastic_media::probe::ProbeKind::Audio);
            let index = video.map(|_| plastic_media::probe::pts_index_cached(&file)).transpose()?;
            Ok(json!({
                "kind": p.kind,
                "duration": p.duration,
                "video": video.map(|v| json!({
                    "width": v.width, "height": v.height, "codec": v.codec, "avg_fps": v.avg_fps,
                    "frames": index.as_ref().map(|i| i.len()), "keyframes": index.as_ref().map(|i| i.keyframes.len()),
                })),
                "audio": p.audio.as_ref().map(|a| json!({ "sample_rate": a.sample_rate, "channels": a.channels, "codec": a.codec })),
            }))
        }
        Cmd::Show { project } => {
            let (p, revision) = Project::load_revision(&project)?;
            Ok(json!({
                "id": p.id,
                "revision": revision,
                "name": p.name,
                "media_count": p.media.len(),
                "canvas": p.canvas,
                "duration": p.duration().secs(),
                "frames": frame_count(&p),
                "tracks": p.tracks.iter().map(|t| json!({ "name": t.name, "kind": t.kind, "items": t.items.len() })).collect::<Vec<_>>(),
                "problems": p.problems(),
                "unsupported": p.unsupported_count(),
            }))
        }
        Cmd::Look { project, mut at, fresh, out, width, format, range, every, sheet, stats, compare, reference, against, against_offset, throwaway } => {
            match range[..] {
                [] => {}
                [a, b] => at.extend(inspect::range_times(a, b, every)?),
                _ => bail!("--range takes two times: A,B"),
            }
            let (mut p, playhead, rendered_state) = if fresh {
                (Project::load(&project)?, 0., "saved")
            } else {
                live_look::load(&project)?
            };
            if at.is_empty() {
                at.push(playhead);
            }
            let indices = at.iter().map(|&t| {
                let time = Time::try_from_secs(t).filter(|_| t >= 0.)
                    .context("time must be finite, nonnegative, and representable in flicks")?;
                Ok(time.frame_floor(p.canvas.fps))
            }).collect::<Result<Vec<_>>>()?;
            let matte_fallbacks = look_without_missing_mattes(&mut p, &project, &indices);
            let requested: Vec<_> = indices.iter().map(|&k| k..k + 1).collect();
            plastic_render::pass::require_valid_shaders(&p, p.canvas.fps, &requested)?;
            let against = against.as_deref().map(|file| visual::Against::open(file, against_offset)).transpose()?;
            let mut against_tiles = Vec::new();
            let reference = reference.as_deref().map(|r| still_of(&p, &project, r)).transpose()?;
            let stats = stats || reference.is_some();
            let target = reference.as_ref().map(|(w, h, px)| plastic_core::grade::measure(px, *w, *h));
            let mut frames = Frames::new(std::sync::Arc::new(p.clone()), &project, p.canvas.width, p.canvas.height)?;
            let mut plain = if compare {
                let mut f = Frames::new(std::sync::Arc::new(p.clone()), &project, p.canvas.width, p.canvas.height)?;
                f.grades = false;
                Some(f)
            } else {
                None
            };
            let scratch = out.is_none().then(TempDir::new).transpose()?;
            let out = out.as_deref().or_else(|| scratch.as_ref().map(|dir| dir.0.as_path())).expect("output path");
            std::fs::create_dir_all(out).with_context(|| format!("create {}", out.display()))?;
            if compare {
                std::fs::create_dir_all(out.join("before"))?;
            }
            let (mut tiles, mut labels, mut report) = (Vec::new(), Vec::new(), Vec::new());
            if let Some((w, h, px)) = &reference {
                let path = out.join("reference.png");
                write_png(&path, *w, *h, px)?;
                if compare {
                    tiles.push(path.clone());
                    labels.push("reference".to_string());
                }
                tiles.push(path);
                labels.push("reference".to_string());
            }
            let measure = |rgba: &[u8]| {
                let m = plastic_core::grade::measure(rgba, p.canvas.width, p.canvas.height);
                let d = target.as_ref().map(|t| plastic_core::grade::distance(&m, t));
                (m, d)
            };
            let root = repo_root();
            let mut names = std::collections::HashSet::new();
            for (ordinal, (&t, &k)) in at.iter().zip(&indices).enumerate() {
                let mut name = format!("frame-{t:.3}.{format}");
                if !names.insert(name.clone()) {
                    name = format!("frame-{t:.3}-{ordinal}.{format}");
                }
                let path = out.join(&name);
                // Every layer is drawn from frame k, the frame an export shows at t.
                let snapped = Time::of_frame(k, p.canvas.fps).secs();
                let mut row = json!({ "at": t, "frame_time": snapped, "frame": path, "source": if rendered_state == "live" { "live-fresh" } else { "saved" } });
                let (rgba, mut warnings) = visual::render_look_frame(&mut frames, k, &root)?;
                if let Some(f) = plain.as_mut() {
                    let (before, before_warnings) = visual::render_look_frame(f, k, &root)?;
                    for warning in before_warnings {
                        if !warnings.iter().any(|other| other.item == warning.item && other.error == warning.error) {
                            warnings.push(warning);
                        }
                    }
                    let bpath = out.join("before").join(&name);
                    agent_cli::look_frame(&bpath, p.canvas, width, &before)?;
                    row["before"] = json!(bpath);
                    if stats {
                        let (m, d) = measure(&before);
                        row["before_stats"] = json!(m);
                        if let Some(d) = d {
                            row["before_distance_to_reference"] = json!(d);
                        }
                    }
                    tiles.push(bpath);
                    labels.push(format!("{snapped:.2}s before"));
                }
                if stats {
                    let (m, d) = measure(&rgba);
                    row["stats"] = json!(m);
                    if let Some(d) = d {
                        row["distance_to_reference"] = json!(d);
                    }
                }
                for warning in &warnings {
                    eprintln!("look {t:.3}s: skipped graphic {} ({}): {}", warning.graphic, warning.item, warning.error);
                }
                row["warnings"] = json!(warnings);
                if throwaway && width.is_none() && format == "png" {
                    write_temp_png(&path, p.canvas.width, p.canvas.height, &rgba)?;
                } else {
                    agent_cli::look_frame(&path, p.canvas, width, &rgba)?;
                }
                if let Some(against) = &against {
                    let pair = against.pair(snapped, p.canvas, width, &rgba, out, &name);
                    if let Some(error) = pair.report["error"].as_str() {
                        eprintln!("look {t:.3}s: no reference frame: {error}");
                    }
                    row["against"] = pair.report;
                    against_tiles.push(pair.frame);
                }
                tiles.push(path);
                labels.push(if compare { format!("{snapped:.2}s after") } else { format!("{snapped:.2}s") });
                report.push(row);
            }
            if let Some(sheet) = &sheet {
                match &against {
                    Some(against) => {
                        let snapped_at: Vec<f64> = indices.iter().map(|&k| Time::of_frame(k, p.canvas.fps).secs()).collect();
                        visual::against_sheet(&tiles, &against_tiles, &snapped_at, against.offset(), p.canvas, sheet)?;
                    }
                    None => inspect::contact_sheet(&tiles, &labels, if compare { 2 } else { 4 }, 480, sheet)?,
                }
            }
            // Worst first: the times where the project is furthest from the reference.
            let mut furthest: Vec<_> = report.iter().filter_map(|row| Some((row["at"].as_f64()?, row["against"]["ssim"].as_f64()?))).collect();
            furthest.sort_by(|a, b| a.1.total_cmp(&b.1));
            let against_report = against.as_ref().map(|a| json!({
                "offset": a.offset(),
                "furthest_off": furthest.iter().take(3).map(|(at, ssim)| json!({ "at": at, "ssim": ssim })).collect::<Vec<_>>(),
            }));
            let result = json!({ "out": out, "frames": report, "sheet": sheet, "reference": target, "against": against_report, "rendered_state": rendered_state, "matte_fallbacks": matte_fallbacks });
            if let Some(dir) = scratch { dir.keep(); }
            Ok(result)
        }
        Cmd::Capture { urls, out, project, full_page, public_only, full_motion, selector, width, height, scale, theme, wait } => {
            let theme = agent_cli::capture_theme(&theme);
            ensure!(urls.iter().all(|url| url.starts_with("http://") || url.starts_with("https://")),
                "capture takes http(s) links");
            ensure!(out.is_none() || project.is_none(), "choose either --out or --project");
            ensure!((1..=4096).contains(&width) && (1..=4096).contains(&height)
                && (1.0..=4.0).contains(&scale) && (0.0..=120.0).contains(&wait),
                "capture requires a viewport up to 4096x4096, scale 1 to 4, and wait 0 to 120 seconds");
            let batch = urls.len() > 1;
            let mut folder = project.as_ref().map(|p| p.join("media")).unwrap_or_else(|| PathBuf::from("."));
            let mut explicit = None;
            if let Some(out) = out {
                if out.is_dir() || out.extension().is_none() || out.as_os_str().as_encoded_bytes().ends_with(b"/") {
                    folder = out;
                } else {
                    ensure!(!batch, "multiple URLs require an output directory");
                    if let Some(parent) = out.parent().filter(|p| !p.as_os_str().is_empty()) {
                        folder = parent.to_owned();
                    }
                    explicit = Some(out);
                }
            }
            std::fs::create_dir_all(&folder)?;
            let root = repo_root().canonicalize().context("resolve Plastic checkout for page capture; set PLASTIC_HOME")?;
            // capture.mjs uses createRequire. Supply its real module path even if the
            // script URL encodes spaces or other characters in the checkout path.
            let modules = std::iter::once(root.join("tools/code-render/node_modules"))
                .chain(std::env::var_os("NODE_PATH").iter().flat_map(std::env::split_paths))
                .collect::<Vec<_>>();
            let node_path = std::env::join_paths(modules)?;
            let mut reports = Vec::with_capacity(urls.len());
            for url in urls {
                let mut cmd = std::process::Command::new("node");
                let scratch = TempDir::new_in(&folder)?;
                let ext = explicit.as_deref().and_then(Path::extension).and_then(|e| e.to_str()).unwrap_or("png");
                let staged = scratch.0.join(format!("capture.{ext}"));
                cmd.env("NODE_PATH", &node_path)
                    .arg(root.join("tools/capture/capture.mjs")).arg(&url).arg(&staged);
                let _browser_scratch = plastic_media::code::BrowserScratch::for_command(&mut cmd)?;
                cmd.args(["--width", &width.to_string(), "--height", &height.to_string(), "--scale", &scale.to_string(), "--theme", theme, "--wait", &wait.to_string()]);
                if full_page {
                    cmd.arg("--full-page");
                }
                if public_only {
                    cmd.arg("--public-only");
                }
                if full_motion {
                    cmd.arg("--full-motion");
                }
                // An error page is fine to inspect, but never add it to a project as media.
                if project.is_some() {
                    cmd.arg("--fail-on-http-error");
                }
                if let Some(sel) = &selector {
                    cmd.args(["--selector", sel]);
                }
                let res = cmd.stdin(std::process::Stdio::null()).output().context("run node for capture (install Node)")?;
                if !res.status.success() {
                    bail!("capture failed: {}", String::from_utf8_lossy(&res.stderr).trim());
                }
                let mut info: serde_json::Value = serde_json::from_slice(&res.stdout).context("capture output")?;
                let out = match &explicit {
                    Some(out) => out.clone(),
                    None => {
                        let stem = url.split_once("://").unwrap_or(("", &url)).1
                            .split(['?', '#']).next().unwrap_or("")
                            .chars().map(|ch| if ch.is_ascii_alphanumeric() || ch == '.' { ch } else { '-' })
                            .take(100).collect::<String>();
                        reserve_output(&folder, &format!("{}.png", stem.trim_matches(['-', '.'])))?
                    }
                };
                if let Err(error) = std::fs::rename(staged, &out) {
                    if explicit.is_none() {
                        let _ = std::fs::remove_file(&out);
                    }
                    return Err(error).with_context(|| format!("publish {}", out.display()));
                }
                info["path"] = json!(out);
                if let Some(warning) = info["warning"].as_str() {
                    eprintln!("capture {url}: {warning}");
                }
                if let Some(p) = &project {
                    let added = add_media_cmd(p, &out, None, None, 0.0, 5.0)?;
                    info["media"] = added["media"].clone();
                }
                reports.push(info);
            }
            Ok(if batch { json!({ "captures": reports }) } else { reports.pop().expect("one capture") })
        }
        Cmd::Package { project, out } => package_cmd(&project, &out),
        Cmd::Grade { project, item, reference, at, strength, dry_run } => grade_cmd(&project, &item, &reference, at, strength, dry_run),
        Cmd::Render { project, out, from, to, bitrate, code_workers, codec, size, fps, no_mattes, target_lufs, limiter_ceiling_dbtp, srt, srt_out, clean, delivery } => {
            delivery.check()?;
            if delivery.any() {
                let own_codec = delivery.presets.is_empty() && !delivery.alpha;
                return export_formats::render_delivery(export_formats::Args {
                    project, out, res: None, size, fps, format: None, codec: own_codec.then_some(codec), from, to, quality: None,
                    bitrate: own_codec.then_some(bitrate), target_lufs, limiter_ceiling_dbtp, code_workers, no_mattes, no_wait: false,
                    include_media: false, colors: None, dither: None, watermark: false, srt, srt_out, vtt_out: None, clean, delivery,
                });
            }
            let mut diary = RenderDiary::new();
            let result = (|| {
                let home = std::env::var_os("HOME").map(PathBuf::from).context("HOME is required to protect open-project media during export")?;
                let initial_project = Project::load(&project)?;
                let srt_out = srt.then(|| srt_out.unwrap_or_else(|| out.with_extension("srt")));
                let destinations = || std::iter::once(out.as_path()).chain(srt_out.as_deref()).collect::<Vec<_>>();
                export_formats::ensure_destinations_are_distinct(&destinations())?;
                let initial_sources = plastic_render::delivery::DeliverySources::discover(&home, &project, &initial_project)?;
                export_formats::ensure_destinations_do_not_alias_sources(&initial_project, &project, initial_sources.paths(), &destinations())?;
                let codec = parse_codec(&codec)?;
                let encoder = match codec {
                    plastic_media::encode::Codec::H264 | plastic_media::encode::Codec::H264Mov |
                        plastic_media::encode::Codec::H264Mkv => plastic_media::encode::h264_encoder(),
                    plastic_media::encode::Codec::Hevc => "hevc_videotoolbox",
                    plastic_media::encode::Codec::ProRes => "prores_videotoolbox",
                    plastic_media::encode::Codec::ProRes4444 => "prores_ks",
                    plastic_media::encode::Codec::Vp9 => "libvpx-vp9",
                };
                eprintln!("{}", json!({"event": "export.encoder", "encoder": encoder}));
                let mattes = if no_mattes { Vec::new() } else { prepare_mattes(&project, &|p| {
                    plastic_render::export::require_no_placeholders(p)?;
                    let (fps, range) = render_range(p, from, to, fps)?;
                    plastic_render::pass::require_valid_shaders(p, fps, std::slice::from_ref(&range))
                })? };
                let mut p = Project::load(&project)?;
                plastic_render::export::require_no_placeholders(&p)?;
                let source_project = p.clone();
                let sources = plastic_render::delivery::DeliverySources::discover(&home, &project, &source_project)?;
                export_formats::ensure_destinations_do_not_alias_sources(&source_project, &project, sources.paths(), &destinations())?;
                let size = size.as_deref().map(parse_size).transpose()?;
                let (out_fps, range) = render_range(&p, from, to, fps)?;
                let srt_text = srt_out.as_ref().map(|_| plastic_render::delivery::caption_srt(
                    &p,
                    Time::of_frame(range.start, out_fps)..Time::of_frame(range.end, out_fps),
                )).transpose()?;
                let joins::Report { joins, join_check_errors } = {
                    let join_range = (from.is_some() || to.is_some()).then(|| {
                        let fps = f64::from(out_fps);
                        range.start as f64 / fps..range.end as f64 / fps
                    });
                    let report = joins::Scan::new(&p, &project).report_in(join_range);
                    report.warn();
                    report
                };
                if p.tracks.iter().any(|track| track.solo) {
                    for track in &mut p.tracks {
                        track.muted |= !track.solo;
                    }
                }
                let staged = export_formats::StagedOutput::new(&out)?;
                let opts = ExportOptions { out: staged.path().to_owned(), frames: Some(range), bitrate_mbps: bitrate, repo_root: repo_root(), code_workers, cancel: Default::default(), codec, size, fps };
                let render_project = if clean { plastic_render::delivery::without_burned_captions(&p) } else { p.clone() };
                let mut last = (String::new(), 0u64);
                let mut stage_started = std::time::Instant::now();
                let progress = &mut |stage: &str, done: u64, of: u64| {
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
                };
                let audio = plastic_render::export::AudioExportOptions { target_lufs, limiter_ceiling_dbtp };
                let needs_features = audio != Default::default() || clean || srt;
                let (stats, audio_report) = if !needs_features {
                    let stats = export(&p, &project, &opts, progress)?;
                    (stats, None)
                } else {
                    let report = plastic_render::export::export_with_features(
                        &render_project, &project, &opts,
                        plastic_render::export::ExportFeatures { audio, ..Default::default() },
                        progress,
                    )?;
                    (report.stats, report.audio)
                };
                staged.publish(|| {
                    let current_sources = sources.refresh_paths(&source_project)?;
                    export_formats::ensure_destinations_do_not_alias_sources(&source_project, &project, &current_sources, &destinations())
                })?;
                let mut result = json!({ "out": out, "stats": stats, "mattes": mattes, "joins": joins, "join_check_errors": join_check_errors });
                if let Some(audio) = audio_report {
                    result["audio"] = json!(audio);
                }
                if let Some(srt_text) = srt_text {
                    let path = srt_out.as_ref().expect("SRT output accompanies SRT text").clone();
                    export_formats::write_srt(&path, &srt_text, || {
                        let current_sources = sources.refresh_paths(&source_project)?;
                        export_formats::ensure_destinations_do_not_alias_sources(&source_project, &project, &current_sources, &destinations())
                    })?;
                    result["srt"] = json!(path);
                }
                Ok(result)
            })();
            diary.finish(&result);
            result
        }
        Cmd::History { project } => {
            let revs = plastic_core::history::list(&project)?;
            Ok(json!({ "revisions": revs }))
        }
        Cmd::Undo { project, rev } => {
            let p = plastic_core::history::undo_timeline(&project, rev, |before, restored| {
                graphic_gate::require_clean(before, restored, &project, "not restored, the project is unchanged")
            })?;
            Ok(json!({ "restored": rev, "items": p.item_count(), "duration": p.duration().secs() }))
        }
        Cmd::Media { cmd } => match cmd {
            MediaCmd::Proxy(args) => proxy_cmd::run(args),
            MediaCmd::ProxyCli { args, fps } => proxy_cmd::run_with_fps(args, fps),
            MediaCmd::AddCli(args) => media_tools::add(args),
            MediaCmd::ProxyJob { id } => media_tools::proxy_job_status(&id),
            MediaCmd::Stabilize { project, media, mode, strength, max_zoom, report, refresh, apply_all, from, to, pro } => {
                stabilize_cmd::run(&project, &media, stabilize_cmd::Options {
                    settings: pro.settings(&mode, strength, max_zoom)?, report, refresh, apply_all, from, to,
                })
            }
            MediaCmd::Add { project, file, files, id, track, at, still, no_copy, copy, download } =>
                media_tools::add(media_tools::AddArgs { project, file, files, id, track, at, still, no_copy, copy, res: None, no_wait: false, no_proxy: false, proxy_later: false, fps: None, download }),
            MediaCmd::Scenes { file, media, threshold } => {
                if let Some(media) = media {
                    let project = library::resolve_arg(&shellexpand_home(&file.to_string_lossy()))?;
                    let source = audio_tools::source_file(&Project::load(&project)?, &project, &media)?;
                    media_tools::project_scenes(&project, &source, threshold)
                } else {
                    Ok(json!({ "cuts": media_tools::scenes(&file, threshold)? }))
                }
            }
            MediaCmd::Grab { file, media, out, options } => {
                let file = agent_cli::project_media(file, media.as_deref())?;
                media_inspect::grab(&file, out, options)
            }
            MediaCmd::Measure(m) => {
                let file = agent_cli::project_media(m.file, m.media.as_deref())?;
                media_inspect::measure(&file, m.at, &m.area, m.threshold, m.points.as_deref())
            }
            MediaCmd::Sheet { project, media, grid, columns, tile_width, out } =>
                media_inspect::sheet(&project, &media, grid, columns, tile_width, &out),
            MediaCmd::Levels { project, media, at } => {
                let file = agent_cli::project_media(project, Some(&media))?;
                media_inspect::levels(&file, at)
            }
            MediaCmd::Filmstrip { file, media, count, every, at, columns, out, width } => agent_cli::with_output(out, "filmstrip.png", |out| {
                let file = agent_cli::project_media(file, media.as_deref())?;
                Ok(json!({ "out": out, "times": media_tools::filmstrip(&file, count, every, at, columns, &out, width)? }))
            }),
            MediaCmd::Probe { project, media } => {
                let file = agent_cli::project_media(project, Some(&media))?;
                let mut report = run(Cmd::Probe { file: file.clone() })?;
                report["path"] = json!(file.canonicalize()?);
                Ok(report)
            }
            MediaCmd::Matte(args) => media_inspect::matte(args),
            MediaCmd::Cutout(args) => media_inspect::cutout(args),
            MediaCmd::Ls { project, all: _ } => {
                let p = Project::load(&project)?;
                let transcribed = media_inspect::transcribed_sources(&project);
                let import_cache = media_tools::ImportCache::load(&project);
                let used = |id: &str| p.tracks.iter().flat_map(|t| &t.items).filter(|i| i.content.media_sources().any(|source| source == id)).count();
                Ok(json!({ "media": p.media.iter().map(|(id, m)| json!({
                    "id": id, "name": m.name, "kind": m.kind, "path": p.media_path(&project, id),
                    "exists": p.media_path(&project, id).is_some_and(|f| f.exists()) || matches!(m.kind, plastic_core::model::MediaKind::Code { .. }),
                    "items": used(id),
                    "transcript": media_inspect::transcript_status(&project, id, m, &transcribed),
                    "derivatives": import_cache.derivatives(id, p.media_path(&project, id).as_deref()),
                    "proxy_status": match plastic_media::proxy::proxy_status(&p, &project, id) {
                        Ok(status) => json!(status),
                        Err(error) => json!({ "state": "unavailable", "error": error.to_string() }),
                    },
                })).collect::<Vec<_>>() }))
            }
            MediaCmd::Rm { project, id, ids } => {
                media_tools::remove(&project, std::iter::once(id).chain(ids).collect())
            }
            MediaCmd::Relink { project, id, file, folder } => {
                if let Some(folder) = folder {
                    return relink::folder(&project, &folder);
                }
                relink::one(&project, &id.context("media is required")?, &file.context("path is required")?)
            }
        },
        Cmd::Audio { cmd } => match cmd {
            AudioCmd::Sync(args) => audio_edit::sync(args),
            AudioCmd::Compress(args) => audio_edit::compress(args),
            AudioCmd::Fx(args) => audio_edit::fx(args),
            AudioCmd::Duck(args) => audio_edit::duck(args),
            AudioCmd::Transcribe(args) => agent_audio::transcribe(args),
            AudioCmd::Search { project, phrase } => agent_audio::search(&project, &phrase),
            AudioCmd::Captions(args) => agent_audio::captions(args),
            AudioCmd::Process(args) => agent_audio::process(args),
            AudioCmd::Clean { project, media, hum, replace } => {
                use plastic_core::model::{Media, MediaKind};
                let (mut p, rev) = Project::load_revision(&project)?;
                let source = audio_tools::resolve_source(&p, &project, &media)?;
                let stem = source.output_stem();
                let source_id = source.id.map(str::to_owned);
                let src = source.path;
                let new_id = (1..).map(|n| if n == 1 { format!("{stem}-clean") } else { format!("{stem}-clean-{n}") }).find(|id| !p.media.contains_key(id)).unwrap_or_default();
                let work = TempDir::new()?;
                let generated = work.0.join(format!("{new_id}.wav"));
                let kind = if hum { plastic_media::process::Cleanup::Hum } else { plastic_media::process::Cleanup::Voice };
                plastic_media::process::clean(&src, &generated, kind)?;
                let duration = secs_to_time(plastic_media::probe::probe(&generated)?.duration);
                let file = plastic_core::history::with_asset_write(&project, || {
                    std::fs::create_dir_all(project.join("media"))?;
                    let file = reserve_output(&project.join("media"), &format!("{new_id}.wav"))?;
                    if let Err(error) = move_to_reserved(&generated, &file) {
                        let _ = std::fs::remove_file(&file);
                        return Err(error.into());
                    }
                    Ok(file)
                })?;
                let files = PendingFiles(vec![file.clone()]);
                let rel = file.strip_prefix(&project)?.to_path_buf();
                let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
                plastic_core::ops::add_media(&mut p, &new_id, Media { name, path: rel, kind: MediaKind::Audio { duration } })?;
                let moved = match audio_edit::save_replacement(&mut p, &project, &format!("audio clean {media}"),
                    &rev, source_id.as_deref().filter(|_| replace), &new_id) {
                    Ok(moved) => moved,
                    Err(error) => {
                        if plastic_core::history::is_post_commit_error(&error) {
                            files.keep();
                            return Err(error);
                        }
                        match Project::load(&project) {
                            Ok(saved) if saved.media.values().any(|asset| project.join(&asset.path) == file) => {
                                files.keep();
                                return Err(error).context("the cleaned WAV was saved, but history cleanup did not finish");
                            }
                            Err(check) => {
                                files.keep();
                                return Err(error).context(format!("kept the cleaned WAV because the saved project could not be checked: {check:#}"));
                            }
                            _ => return Err(error),
                        }
                    }
                };
                files.keep();
                Ok(json!({ "media": new_id, "items_switched": moved }))
            }
            AudioCmd::Separate { project, media, mode, place, setup } => {
                use plastic_core::model::{Content, Item, Media, MediaKind};
                use plastic_media::separate::Mode;
                if setup {
                    return Ok(json!({ "ready": plastic_media::separate::setup()? }));
                }
                let (project, media) = (project.context("project is required")?, media.context("media is required")?);
                let (mut p, rev) = Project::load_revision(&project)?;
                let source = audio_tools::resolve_source(&p, &project, &media)?;
                let stem = source.output_stem();
                let source_id = source.id.map(str::to_owned);
                let src = source.path;
                let mode = if mode == "deecho" { Mode::Deecho } else { Mode::Dialogue };
                let work_dir = TempDir::new()?;
                let work = work_dir.0.join("separate");
                let out = plastic_media::separate::separate(&src, &work, mode, &plastic_media::cancel::Cancel::new())?;
                // (label, track name, stem): every stem becomes project media named <media>-<label>.
                let stems: Vec<(&str, &str, PathBuf)> = [("dialogue", "Dialogue", out.dialogue), ("music", "Music", out.music), ("deecho", "De-echoed audio", out.cleaned)]
                    .into_iter()
                    .filter_map(|(label, track, path)| path.map(|path| (label, track, path)))
                    .collect();
                let mut added = Vec::new();
                plastic_core::history::with_asset_write(&project, || {
                    std::fs::create_dir_all(project.join("media"))?;
                    for (label, track, path) in &stems {
                        let duration = secs_to_time(plastic_media::probe::probe(path)?.duration);
                        let (new_id, rel) = publish_stem(&p, &project, path, &format!("{stem}-{label}"))?;
                        plastic_core::ops::add_media(&mut p, &new_id, Media { name: format!("{new_id}.wav"), path: rel, kind: MediaKind::Audio { duration } })?;
                        added.push((new_id, *label, *track));
                    }
                    Ok(())
                })?;
                let mut placed = 0;
                let mut speech_stem = None;
                if place && let Some(source_id) = source_id.as_deref() {
                    // Every clip that plays this media's sound, with its track's state.
                    let users: Vec<(Item, [bool; 4])> = p.tracks.iter()
                        .flat_map(|t| t.items.iter().map(move |i| (i, [t.visible, t.muted, t.locked, t.solo])))
                        .filter(|(i, _)| i.content.sound().is_some_and(|(media, ..)| media == source_id))
                        .map(|(i, state)| (i.clone(), state))
                        .collect();
                    for (clip, state) in &users {
                        // A retry makes fresh media ids, but must not layer a second copy of stems already placed.
                        if added.iter().any(|(_, label, _)| plastic_core::ops::find(&p, &format!("{}-{label}", clip.id)).is_some()) {
                            continue;
                        }
                        let Some((_, src_in, gain, speed)) = clip.content.sound() else { continue };
                        let mut replaced = false;
                        for (new_id, label, name) in &added {
                            let track = separated_stem_track(&mut p, name, *state)?;
                            // A stem is as long as the source's audio stream, which can end before its container (and so
                            // before the clip): stop the stem item where its audio ends.
                            let stem_len = match p.media.get(new_id).map(|m| &m.kind) {
                                Some(MediaKind::Audio { duration }) => *duration,
                                _ => clip.end - clip.start,
                            };
                            let Some(item) = separated_stem_item(clip, new_id, label, src_in, gain, speed, stem_len) else { continue };
                            // A stem track copied from a locked track stays locked, but its lock must not block this insert.
                            let ti = p.tracks.iter().position(|t| t.id == track).context("stem track")?;
                            let locked = std::mem::replace(&mut p.tracks[ti].locked, false);
                            let inserted = plastic_core::ops::apply(&mut p, &plastic_core::ops::Op::Insert { track, item: Box::new(item) });
                            p.tracks[ti].locked = locked;
                            inserted?;
                            replaced = true;
                            if *label != "music" { speech_stem = Some((source_id, new_id.as_str())); }
                        }
                        if !replaced { continue; }
                        // The original sound would play twice: silence it (video loses its audio, audio goes to volume 0).
                        if let Some((ti, ii)) = plastic_core::ops::find(&p, &clip.id) {
                            match &mut p.tracks[ti].items[ii].content {
                                Content::Video { audio, .. } => *audio = None,
                                Content::Audio { gain, .. } => gain.volume = 0,
                                _ => {}
                            }
                        }
                        placed += 1;
                    }
                }
                let label = format!("audio separate {media}");
                if let Some((source, stem)) = speech_stem
                    && let Some(snapshot) = plastic_core::history::read_sidecar(&project, "transcript.json")?
                    && let Ok(mut words) = parse_transcript(&snapshot)
                    && align_transcript(&mut words, source, stem)
                {
                    let updated = serde_json::to_vec_pretty(&words)?;
                    plastic_core::history::save_with_history_and_sidecar_if_revision(
                        &p, &project, &label, &rev, "transcript.json", &updated, Some(&snapshot),
                    )?;
                } else {
                    save(&p, &project, &label, &rev)?;
                }
                Ok(json!({ "media": added.iter().map(|(id, label, _)| json!({ "id": id, "label": label })).collect::<Vec<_>>(), "clips_placed": placed }))
            }
            AudioCmd::Normalize { project, target, ceiling } => {
                let (mut p, rev) = Project::load_revision(&project)?;
                let measure = |p: &Project| -> Result<plastic_media::loudness::Loudness> {
                    ensure_audio(p)?;
                    let (_tmp, wav) = mix_project(p, &project)?;
                    plastic_media::loudness::loudness(&wav, None)
                };
                let before = measure(&p)?;
                if !before.true_peak_dbtp.is_finite() || !before.max_volume_db.is_finite() {
                    return Ok(json!({
                        "changed": false,
                        "reason": "silent_mix",
                        "message": "The measured mix is silent, so normalization made no change.",
                        "requested_target_lufs": target,
                        "ceiling_dbtp": ceiling,
                        "before": before,
                        "after": before,
                        "gain_db": 0.0,
                        "items_at_max_volume": 0
                    }));
                }
                let desired_gain_db = target - before.integrated_lufs;
                let peak_limited_gain_db = ceiling - before.true_peak_dbtp;
                let db = plastic_media::process::normalize_gain_db(before.integrated_lufs, before.true_peak_dbtp, target, ceiling);
                if db == 0.0 {
                    let (reason, message) = if desired_gain_db == 0.0 {
                        ("already_at_target", format!("The mix is already at {target:.1} LUFS; normalization made no change."))
                    } else if desired_gain_db > 0.0 && peak_limited_gain_db == 0.0 {
                        ("at_true_peak_ceiling", format!(
                            "The mix is at the {ceiling:.1} dBTP ceiling at {:.1} LUFS, below the {target:.1} LUFS target. Gain-only normalization cannot raise it; use export mastering with --target-lufs {target:.1} and --limiter-ceiling-dbtp {ceiling:.1} to raise loudness under a limiter.",
                            before.integrated_lufs
                        ))
                    } else {
                        ("no_gain_required", "The requested loudness and true-peak limits require no gain change.".to_owned())
                    };
                    return Ok(json!({
                        "changed": false,
                        "reason": reason,
                        "message": message,
                        "requested_target_lufs": target,
                        "ceiling_dbtp": ceiling,
                        "gain_db": db,
                        "before": before,
                        "after": before,
                        "items_at_max_volume": 0
                    }));
                }
                let factor = 10f64.powf(db / 20.0);
                let mut clamped = 0;
                let mut changed_items = 0;
                let solo = p.tracks.iter().any(|t| t.solo);
                for t in p.tracks.iter_mut().filter(|t| t.visible && !t.muted && (!solo || t.solo)) {
                    for i in t.items.iter_mut().filter(|item| !item.hidden && item.end > item.start) {
                        let mut gain = match &mut i.content {
                            plastic_core::model::Content::Audio { gain, speed, .. }
                                if !speed.reverse && !gain.is_silent() => Some(gain),
                            plastic_core::model::Content::Video { media, audio: Some(gain), speed, .. }
                                if !speed.reverse
                                    && !gain.is_silent()
                                    && matches!(p.media.get(media).map(|m| &m.kind), Some(plastic_core::model::MediaKind::Audio { .. } | plastic_core::model::MediaKind::Video { has_audio: true, .. })) => Some(gain),
                            _ => None,
                        };
                        let keys = gain.as_ref().and_then(|g| g.fx.volume_keyframes).filter(|keys| !keys.is_empty());
                        if let (Some(g), Some(keys)) = (gain.as_mut(), keys) {
                            let scaled: Vec<_> = keys.as_slice().iter().map(|key| plastic_core::model::Keyframe { value: (f64::from(key.value) * factor).round().clamp(0.0, 200.0) as f32, ..*key }).collect();
                            clamped += usize::from(keys.as_slice().iter().any(|key| (f64::from(key.value) * factor).round() > 200.0));
                            g.fx.volume_keyframes = Some(plastic_core::fx::Keys::new(&scaled)?);
                            changed_items += usize::from(g.fx.volume_keyframes != Some(keys));
                        } else if let Some(g) = gain {
                            let previous = g.volume;
                            let v = (g.volume as f64 * factor).round();
                            if v > 200.0 {
                                clamped += 1;
                            }
                            g.volume = v.clamp(0.0, 200.0) as u16;
                            changed_items += usize::from(g.volume != previous);
                        }
                    }
                }
                if changed_items == 0 {
                    let reason = if db > 0.0 && clamped > 0 {
                        "all_items_at_max_volume"
                    } else {
                        "no_gain_applied"
                    };
                    let message = if reason == "all_items_at_max_volume" {
                        format!("The mix needs {db:.1} dB of gain, but every affected clip is already at maximum volume. No project revision was saved. Use export mastering with --target-lufs {target:.1} and --limiter-ceiling-dbtp {ceiling:.1} to raise loudness under a limiter.")
                    } else {
                        "The requested normalization did not change any clip gain, so no project revision was saved.".to_owned()
                    };
                    return Ok(json!({
                        "changed": false, "reason": reason, "message": message,
                        "requested_target_lufs": target, "ceiling_dbtp": ceiling,
                        "gain_db": db, "before": before, "after": before,
                        "items_at_max_volume": clamped
                    }));
                }
                let after = measure(&p)?;
                save(&p, &project, &format!("audio normalize {target} LUFS"), &rev)?;
                Ok(json!({ "changed": true, "gain_db": db, "before": before, "after": after, "items_at_max_volume": clamped }))
            }
            AudioCmd::Loudness { project, media_arg, media, from, to } => {
                let p = Project::load(&project)?;
                let (_tmp, file) = audio_source(&p, &project, media.as_deref().or(media_arg.as_deref()))?;
                Ok(json!(plastic_media::loudness::loudness(&file, range_of(&file, from, to)?)?))
            }
            AudioCmd::Silence { project, media, threshold, min } => {
                let p = Project::load(&project)?;
                audio_tools::silence(&audio_tools::source_file(&p, &project, &media)?, threshold, min, 0.1)
            }
            AudioCmd::Beats { project, media, from, to, every, markers, pulse, amount } => {
                let (p, rev) = load_at(&project, None)?;
                let file = audio_tools::source_file(&p, &project, &media)?;
                let mut found = plastic_media::beats::detect(&file, range_of(&file, from, to)?)?;
                found.beats = found.beats.into_iter().step_by(every as usize).collect();
                let mut reply = json!(found);
                let mut next = p.clone();
                if markers {
                    reply["markers"] = json!(audio_tools::mark_beats(&mut next, &project, &file, &found.beats)?);
                }
                if let Some(item) = &pulse {
                    reply["pulses"] = json!(audio_tools::pulse_on_beats(&mut next, &project, &file, &found.beats, item, amount)?);
                }
                if markers || pulse.is_some() {
                    let what = if pulse.is_some() { "pulse on" } else { "mark" };
                    reply["revision"] = json!(save_timeline(&next, &project, &format!("{what} beats of {media}"), &rev)?);
                }
                Ok(reply)
            }
            AudioCmd::Waveform { project, media, out, width, height, from, to } => agent_cli::with_output(out, "waveform.png", |out| {
                let p = Project::load(&project)?;
                let file = audio_tools::source_file(&p, &project, &media)?;
                audio_tools::waveform(&file, &out, width, height, range_of(&file, from, to)?)
            }),
            AudioCmd::Levels { project, media_arg, media, points, from, to } => {
                let p = Project::load(&project)?;
                let (_tmp, file) = audio_source(&p, &project, media.as_deref().or(media_arg.as_deref()))?;
                Ok(json!(plastic_media::loudness::level_windows(&file, range_of(&file, from, to)?, points)?))
            }
        },
        Cmd::Set { project, item, patch, expect_rev } => {
            let set: serde_json::Value = serde_json::from_str(&patch).context("patch must be JSON")?;
            let (before, rev) = load_at(&project, expect_rev.as_deref())?;
            let mut p = before.clone();
            plastic_core::ops::apply(&mut p, &plastic_core::ops::Op::Patch { item: item.clone(), set })?;
            graphic_gate::require_clean(Some(&before), &p, &project, "not set, the project is unchanged")?;
            let written_rev = save_timeline(&p, &project, &format!("set {item}"), &rev)?;
            Ok(json!({ "item": item, "revision": written_rev }))
        }
        Cmd::Motion { cmd } => motion_cmd::run(cmd),
        Cmd::Graphic { project, file, at, duration, track, check: _, assets } => graphic_cmd(&project, &file, at, duration, track, &assets),
        Cmd::Voice { project, text, at, voice, track, captions, engine } => voice_cmd(&project, &text, at, voice.as_deref(), track, captions, &engine),
        Cmd::Stock(args) => stock::run(args),
        Cmd::Fonts { cmd } => fonts::run(cmd),
        Cmd::Cutout { project, item, invert, track, in_place, subject } => cutout_cmd(&project, &item, invert, track, in_place, subject),
        Cmd::Mattes { project, ranges } => mattes_cmd(&project, &ranges),
        Cmd::Projects { root } => library::list(root.as_deref()),
        Cmd::Project { cmd: agent_cli::ProjectCmd::Open { project, at, focus } } => {
            if let Some(at) = at { checked_seconds(at)?; }
            if app_state(&project).is_err() { agent_cli::preview_executable()?; }
            let prepared = match library::prepare_open(&project) {
                Ok(prepared) => prepared,
                Err(error) if focus => return agent_cli::recover_failed_open(&project, at, error),
                Err(error) => return Err(error),
            };
            let mut report = agent_cli::open(&prepared.path, at, focus)?;
            report["missing_media"] = json!(prepared.missing_media);
            Ok(report)
        }
        Cmd::Project { cmd } => agent_cli::project(cmd),
        Cmd::Generate { cmd } => generate::run(cmd),
        Cmd::Recipes { cmd } => recipes::run(cmd),
        Cmd::Fx { cmd } => fx_cmd::run(cmd),
        Cmd::Track(args) => track_cmd::run(args),
        Cmd::Retime(args) => retime_cmd::run(args),
        Cmd::Freeze(args) => freeze_cmd::run(args),
        Cmd::Scopes(args) => scopes_cmd::run(args),
        Cmd::Color { cmd } => color_cmd::run(cmd),
        Cmd::Export(args) => export_formats::run(args),
        Cmd::Jobs { cmd } => jobs::run(cmd),
        Cmd::Download(args) => agent_cli::download_cli(args),
        Cmd::Doctor => agent_cli::doctor(),
        Cmd::Screenshot { out_or_project, project_or_out } => {
            let (out, project) = if Path::new(&out_or_project).extension().is_some_and(|ext| ext.eq_ignore_ascii_case("png")) {
                (Some(PathBuf::from(out_or_project)), project_or_out)
            } else {
                (project_or_out.map(PathBuf::from), Some(out_or_project))
            };
            let project = app_windows::target(project.as_deref().map(library::resolve_arg).transpose()?)?;
            agent_cli::with_output(out, "editor.png", |out| app_shot::screenshot(&project, &out))
        }
        Cmd::Docs { topic } => Ok(json!({ "markdown": docs::get(topic.as_deref())? })),
        Cmd::Skills { cmd } => agent_install::run(cmd, false),
        Cmd::Update(args) => update::run(args),
        Cmd::Parity { area, id, report, mode, jobs, skip_kinds, svg, readme, from_report, ledger } => parity::run(
            area.as_deref(),
            id.as_deref(),
            report.as_deref(),
            parity::VerifierOptions { jobs, skip_kinds: &skip_kinds, mode: mode.into() },
            parity::HeatmapOptions {
                svg: svg.as_deref(),
                readme: readme.as_deref(),
                from_report: from_report.as_deref(),
                from_ledger: ledger.from_ledger,
                last_full_run: ledger.last_full_run.as_deref(),
            },
        ),
        Cmd::Code { cmd: CodeCmd::Check { file, duration, width, height, fps, frames, at, sheet, out, assets, no_render } } =>
            code_check::check(&file, duration, (width, height), fps, (!no_render).then_some((frames, &at, sheet.as_deref(), out.as_deref())), &assets),
        Cmd::Transcript { cmd: TranscriptCmd::Export { project, format, out, words } } => {
            let p = Project::load(&project)?;
            let cues = export_text::cues(&spoken_words(&p, &project)?, words)?;
            let text = export_text::render(&format, &cues)?;
            std::fs::write(&out, text).with_context(|| format!("write {}", out.display()))?;
            Ok(json!({ "out": out, "format": format, "cues": cues.len() }))
        }
        Cmd::Preview { project, from, to, out, no_mattes } => {
            let out = out.unwrap_or_else(|| project.join(".plastic").join("preview.mp4"));
            let mattes = if no_mattes { Vec::new() } else { prepare_mattes(&project, &|p| preview::preflight(p, &project, &out, from, to))? };
            let mut report = json!(preview::preview(&project, from, to, &out, &plastic_media::cancel::Cancel::new())?);
            report["mattes"] = json!(mattes);
            Ok(report)
        }
        Cmd::App { cmd } => match cmd {
            AppCmd::Open { project, at, focus } => agent_cli::open(&project, at, focus),
            AppCmd::Context { project } => app_windows::context(project),
            AppCmd::Switch { project } => app_windows::switch(&project),
            AppCmd::Close { project } => agent_cli::close_window(project),
            AppCmd::Export { project, out, no_wait } => agent_cli::export_window(project, out, no_wait),
            AppCmd::Screenshot { project, out } => app_shot::screenshot(&app_windows::target(project)?, &out),
            AppCmd::Seek { seconds_or_project, project_or_seconds } => {
                let (at, project) = if let Ok(at) = seconds_or_project.parse::<f64>() {
                    (at, project_or_seconds)
                } else {
                    let at = project_or_seconds.context("seek needs timeline seconds")?.parse::<f64>()?;
                    (at, Some(seconds_or_project))
                };
                let target = project.as_deref().map(library::resolve_arg).transpose()?;
                agent_cli::seek(&app_windows::target(target)?, at)
            }
            AppCmd::Play { project, rate } => {
                let mut command = json!({ "cmd": "play" });
                if let Some(rate) = rate {
                    command["rate"] = json!(rate);
                }
                agent_cli::playback(&app_windows::target(project)?, command)
            }
            AppCmd::Pause { project } => agent_cli::playback(&app_windows::target(project)?, json!({ "cmd": "pause" })),
            AppCmd::Sleep { project } => project_sleep::set(project, true),
            AppCmd::Wake { project } => project_sleep::set(project, false),
            AppCmd::Select { project, item } => app_command(&app_windows::target(Some(project))?, json!({ "cmd": "select", "item": item })),
            AppCmd::Reload { project } => app_command(&app_windows::target(Some(project))?, json!({ "cmd": "reload" })),
            AppCmd::Chat(args) => args.run(),
        },
        Cmd::Sfx { project, kind, at, duration, volume } => {
            let k: plastic_media::sfx::Sfx = kind.parse().map_err(|e| anyhow::anyhow!("{e}"))?;
            let secs = duration.unwrap_or(k.default_secs());
            place_sound(&project, &format!("sfx-{kind}"), &plastic_media::sfx::sfx_samples(k, secs), at, volume, "SFX", &kind)
        }
        Cmd::Music { project, mood, from, to, bpm, volume } => {
            let m: plastic_media::sfx::Mood = mood.parse().map_err(|e| anyhow::anyhow!("{e}"))?;
            let to = match to {
                Some(t) => t,
                None => Project::load(&project)?.duration().secs(),
            };
            if to.partial_cmp(&from) != Some(std::cmp::Ordering::Greater) {
                bail!("music needs a range with --to after --from (the project may be empty)");
            }
            place_sound(&project, &format!("music-{mood}"), &plastic_media::sfx::music_samples(m, to - from, bpm), from, volume, "Music", &format!("{mood} music"))
        }
        Cmd::Voices { search, language, engine: VoiceEngine::Elevenlabs, limit } => {
            Ok(json!({ "engine": "elevenlabs", "voices": elevenlabs::voices(search.as_deref(), language.as_deref(), limit)?,
                "hint": "Pass a voice_id to `plastic voice --engine elevenlabs --voice <id>`. preview_url plays a sample." }))
        }
        Cmd::Voices { search, language, .. } => {
            // Apple's novelty voices: fine for jokes, not for narration.
            const NOVELTY: &[&str] = &["Albert", "Bad News", "Bahh", "Bells", "Boing", "Bubbles", "Cellos", "Good News", "Jester", "Organ", "Superstar", "Trinoids", "Whisper", "Wobble", "Zarvox"];
            let out = std::process::Command::new("say").args(["-v", "?"]).output().context("run say")?;
            let mut voices: Vec<_> = String::from_utf8_lossy(&out.stdout)
                .lines()
                .filter_map(|l| {
                    let (head, sample) = l.split_once('#')?;
                    let mut parts = head.split_whitespace().collect::<Vec<_>>();
                    let lang = parts.pop()?.to_string();
                    let name = parts.join(" ");
                    let quality = if name.contains("(Premium)") { "premium" } else if name.contains("(Enhanced)") { "enhanced" } else if NOVELTY.iter().any(|n| name.starts_with(n)) { "novelty" } else { "standard" };
                    Some((name, lang, quality, sample.trim().to_string()))
                })
                .filter(|(name, lang, ..)| search.as_ref().is_none_or(|s| name.to_lowercase().contains(&s.to_lowercase())) && language.as_ref().is_none_or(|l| lang.starts_with(l.as_str())))
                .collect();
            let rank = |q: &str| ["premium", "enhanced", "standard", "novelty"].iter().position(|x| *x == q).unwrap_or(4);
            voices.sort_by_key(|v| rank(v.2));
            let natural = voices.iter().any(|v| v.2 == "premium" || v.2 == "enhanced");
            Ok(json!({
                "voices": voices.iter().map(|(n, l, q, s)| json!({ "name": n, "language": l, "quality": q, "sample": s })).collect::<Vec<_>>(),
                "hint": if natural { serde_json::Value::Null } else { json!("No Premium or Enhanced voices are installed; add them in System Settings > Accessibility > Spoken Content > System Voice > Manage Voices.") },
            }))
        }
        Cmd::Reframe { project, aspect, out, track_subject, slot_track } => {
            let (mut p, rev) = Project::load_revision(&project)?;
            let before = (p.canvas.width, p.canvas.height);
            let tracked = if track_subject {
                plastic_render::reframe::track_subjects(&mut p, &project, &repo_root(), canvas_for(&aspect)?, slot_track.as_deref())?
            } else {
                Vec::new()
            };
            reframe(&mut p, &aspect)?;
            let dest = out.clone().unwrap_or_else(|| project.clone());
            if let Some(o) = &out {
                // Relative media paths point into the old project; make them absolute for the copy.
                let root = std::fs::canonicalize(&project)?;
                let ids: Vec<String> = p.media.keys().cloned().collect();
                for id in ids {
                    if let Some(m) = p.media.get_mut(&id)
                        && !m.path.as_os_str().is_empty()
                        && m.path.is_relative()
                    {
                        m.path = root.join(&m.path);
                    }
                }
                p.provenance = None;
                p.save_new(o)?;
            } else {
                save(&p, &project, &format!("reframe {aspect}"), &rev)?;
            }
            Ok(json!({ "project": dest, "from": before, "to": (p.canvas.width, p.canvas.height), "tracked": tracked }))
        }
        Cmd::Search { project, phrase } => {
            let p = Project::load(&project)?;
            let hits = phrase_hits(&read_projected_words(&p, &project)?, &phrase)?;
            Ok(json!({ "hits": hits }))
        }
        Cmd::New { video, out } => {
            if out.join("project.json").exists() {
                bail!("{} already exists", out.display());
            }
            let p = new_project(&video, &out)?;
            Ok(json!({ "project": out, "canvas": p.canvas, "duration": p.duration().secs() }))
        }
        Cmd::Captions { project, words, preset } => {
            let (mut p, rev) = Project::load_revision(&project)?;
            let spoken = spoken_words(&p, &project)?;
            let lines = set_captions(&mut p, &spoken, words, &preset)?;
            let (mattes, files) = prepare_caption_mattes(&mut p, &project, &preset)?;
            keep_pending_after_commit(files, save(&p, &project, "captions", &rev).context("save captions"))?;
            Ok(json!({ "caption_lines": lines, "preset": preset, "mattes": mattes }))
        }
        Cmd::Transcribe { project, captions, language, words: per_line, preset } => {
            use plastic_core::model::*;
            let progress = std::env::var("PLASTIC_TRANSCRIBE_PROGRESS").as_deref() == Ok("1");
            let stage = |stage: &str| {
                if progress {
                    eprintln!("{}", json!({"event": "transcription.stage", "stage": stage}));
                }
            };
            stage("prepare");
            let (mut p, rev) = Project::load_revision(&project).context("load project for transcription")?;
            let transcript_snapshot = plastic_core::history::read_sidecar(&project, "transcript.json")?;
            let model = plastic_media::whisper::model_path();
            let mut first = true;
            let (mut heard, language) = transcription::transcribe_project(&p, &project, &language, |wav, lang| {
                if std::mem::take(&mut first) {
                    stage("transcribe");
                }
                plastic_media::whisper::transcribe_detect(wav, &model, lang)
            })?;
            plastic_core::history::recover_legacy_stem_links(&project, &p, &mut heard);
            let transcript = serde_json::to_vec_pretty(&heard)?;
            let mut lines = 0;
            if captions {
                let corrected = plastic_core::history::transcript_with_spelling(transcript_snapshot.as_deref(), &transcript)?;
                let transcript = corrected.as_deref().unwrap_or(&transcript);
                if corrected.is_some() {
                    heard = parse_transcript(transcript)?;
                }
                let words = current_words(&p, &heard);
                stage("create");
                lines = set_captions(&mut p, &words, per_line, &preset)?;
                let (_, files) = prepare_caption_mattes(&mut p, &project, &preset)?;
                let save = plastic_core::history::save_with_history_and_sidecar_if_revision(
                    &p, &project, "transcribe --captions", &rev, "transcript.json", transcript, transcript_snapshot.as_deref(),
                ).context("save captions and transcript");
                keep_pending_after_commit(files, save)?;
            } else {
                plastic_core::history::write_sidecar_if_revision(&project, "transcript.json", &transcript, &rev, transcript_snapshot.as_deref()).context("write transcript")?;
            }
            Ok(json!({ "words": heard.len(), "language": language, "caption_lines": lines, "transcript": project.join("transcript.json") }))
        }
        Cmd::Jumpcut(options) => jumpcut::run(options, true),
        Cmd::Source { cmd } => match cmd {
            SourceCmd::Print { project, tsx, from, lines, filter }
                if tsx || from.is_some() || lines.is_some() || filter.active() => {
                let (p, revision) = Project::load_revision(&project)?;
                let source = filter.print(&project, p, &revision)?;
                let total = source.lines().count();
                let from = from.map_or(1, usize::from).min(total.max(1));
                let count = lines.map_or(usize::MAX, usize::from).min(total.saturating_sub(from - 1));
                let mut page = String::new();
                if filter.active() {
                    page.push_str(timeline_scope::EXCERPT_HEADER);
                    page.push('\n');
                }
                page.extend(source.split_inclusive('\n').skip(from - 1).take(count));
                let mut printed = json!({ "source": page, "from": from, "to": from + count - 1,
                    "lines": total, "revision": revision });
                if filter.active() {
                    printed["read_only"] = json!(true);
                } else {
                    printed["path"] = json!(project.join("timeline.tsx"));
                }
                Ok(printed)
            }
            SourceCmd::Check { project, file, eval, prefer } => {
                let file = source_path(&project, file);
                let text = read_timeline_arg(&project, &file)?;
                if is_tsx(&file, &text, eval) {
                    let (current, revision) = Project::load_revision(&project)?;
                    return mcp::timeline_candidate(&project, (&current, &revision), &file, &text, eval, &prefer, false);
                }
                let (p, mut problems) = parse_source(&text, &project)?;
                let (current, _) = Project::load_revision(&project)?;
                problems.extend(graphic_gate::problems(Some(&current), &p, &project)?);
                Ok(json!({ "ok": problems.is_empty(), "problems": problems, "items": p.item_count(), "duration": p.duration().secs() }))
            }
            SourceCmd::Apply { project, file, expect_rev, eval, prefer } => {
                let (current, read_rev) = load_at(&project, expect_rev.as_deref())?;
                let file = source_path(&project, file);
                let text = read_timeline_arg(&project, &file)?;
                if is_tsx(&file, &text, eval) {
                    return mcp::timeline_candidate(&project, (&current, &read_rev), &file, &text, eval, &prefer, true);
                }
                let (p, mut problems) = parse_source(&text, &project)?;
                problems.extend(graphic_gate::problems(Some(&current), &p, &project)?);
                if !problems.is_empty() {
                    bail!("not applied, the project is unchanged:\n{}", problems.join("\n"));
                }
                let written_rev = save_timeline(&p, &project, "source apply", &read_rev)?;
                Ok(json!({ "applied": true, "revision": written_rev, "items": p.item_count() }))
            }
            SourceCmd::Print { project, .. } => {
                let (p, revision) = Project::load_revision(&project)?;
                Ok(json!({ "revision": revision, "project": p }))
            }
        },
        Cmd::Remote { cmd } => remote_cmd::run(cmd, false).map(|()| serde_json::Value::Null),
        Cmd::Mcp { cmd: Some(cmd) } => agent_install::run(cmd, true),
        Cmd::Mcp { cmd: None } => mcp::serve().map(|()| serde_json::Value::Null),
        Cmd::Verify { project, fix_joins, allow_heal, options } => {
            let range = options.window.bounds()?;
            ensure!(options.fps.is_none_or(joins::track_gaps::valid_fps), "unsupported delivery frame rate");
            mcp_worker::verify_stage(0);
            if inspect::is_bundle(&project) {
                anyhow::ensure!(!fix_joins, "--fix-joins requires a Plastic project; bundle verification is read-only");
                ensure!(range.is_none(), "time ranges require a Plastic project");
                ensure!(options.fps.is_none(), "a delivery frame rate requires a Plastic project");
                ensure!(!options.script_diff, "--script-diff requires a Plastic project");
                let report = inspect::lint_bundle(&project)?;
                mcp_worker::verify_stage(3);
                return Ok(report);
            }
            let (mut p, mut revision) = Project::load_revision(&project)?;
            let duration_before = p.duration();
            let mut problems = if range.is_some() {
                Vec::new()
            } else {
                let text = std::fs::read_to_string(project.join("project.json"))?;
                parse_source(&text, &project)?.1
            };
            mcp_worker::verify_stage(1);
            let confirm_restorations = !options.no_retakes || fix_joins;
            let mut report = joins::Scan::new(&p, &project).confirm_restorations(confirm_restorations)
                .report_in(range.as_ref().map(|range| range.start.secs()..range.end.secs()));
            let (mut flashes, mut flash_ramps) = joins::picture_flashes::scan(&p, &project, range.as_ref());
            let mut repairs = joins::Repairs::default();
            if fix_joins {
                anyhow::ensure!(problems.is_empty(), "not fixed, the project is invalid:\n{}", problems.join("\n"));
                let original = p.clone();
                repairs = joins::repair(&mut p, &project, &report, &flashes, allow_heal, options.fps, range.as_ref());
                if repairs.changed() {
                    graphic_gate::require_clean(Some(&original), &p, &project, "joins not fixed, the project is unchanged")?;
                    let adjusted = repairs.shifted_scope(range.as_ref());
                    report = joins::Scan::new(&p, &project).confirm_restorations(confirm_restorations)
                        .report_in(adjusted.as_ref().map(|r| r.start.secs()..r.end.secs()));
                    (flashes, flash_ramps) = joins::picture_flashes::scan(&p, &project, adjusted.as_ref());
                    revision = save_timeline(&p, &project, "verify --fix-joins", &revision)?;
                }
                report.mark_skipped(&mut repairs.skipped);
            }
            let checked_range = repairs.shifted_scope(range.as_ref());
            let in_scope = |item: &plastic_core::model::Item| {
                checked_range.as_ref().is_none_or(|range| timeline_scope::overlaps(range, item))
            };
            let scoped_media = checked_range.as_ref().map(|_| timeline_scope::media_in(&p,
                p.tracks.iter().flat_map(|track| &track.items).filter(|item| in_scope(item)),
            ));
            if let Some(media) = &scoped_media {
                problems.extend(media.iter().filter_map(|id| missing_source_media(&p, &project, id, &p.media[*id])));
            }
            let unprepared = unprepared_behind_subject(&p);
            let unsupported: Vec<_> = p
                .tracks
                .iter()
                .flat_map(|t| &t.items)
                .filter(|i| in_scope(i))
                .filter_map(|i| {
                    let composition_supported = i.behind_subject()
                        && (i.caption_fallback().is_some() || !unprepared.contains(&i.id.as_str()));
                    let keys: Vec<&String> = i.unsupported.keys().filter(|k| {
                        k.as_str() != joins::provenance::KEY
                            && !i.inert_source_attribute(k)
                            && !(composition_supported && k.as_str() == "captionComposition")
                    }).collect();
                    (!keys.is_empty()).then(|| json!({ "item": i.id, "attributes": keys }))
                })
                .collect();
            if !unsupported.is_empty() {
                problems.push(format!("{} items use attributes plastic does not render", unsupported.len()));
            }
            mcp_worker::verify_stage(2);
            let mut findings = inspect::lint_in(&p, &project, checked_range.as_ref(), options.no_retakes, options.fps);
            findings.extend(flashes.iter().map(joins::picture_flashes::PictureFlash::finding));
            findings.extend(flash_ramps);
            findings.extend(graphic_gate::shader_findings_in(None, &p, checked_range.as_ref()));
            findings.extend(retime_cmd::findings(&p));
            findings.extend(plastic_core::pin::broken(&p).into_iter().map(|(item, message)| inspect::Finding {
                severity: "warning", item: Some(item), message,
                fix: "Point the pin at a video clip in the project or remove it; until then the item stays at its authored position.".into(),
            }));
            findings.extend(proxy_cmd::interlace_findings(&p, &project));
            findings.extend(graphic_gate::verify_in(&p, &project, checked_range.as_ref(), scoped_media.as_ref())?);
            let script = options.script_diff.then(|| {
                match script_diff::scan(&p, &project, checked_range.as_ref().map(|r| r.start.secs()..r.end.secs())) {
                    Ok(report) => {
                        findings.extend(report.findings.iter().map(script_diff::Finding::lint));
                        json!(report)
                    }
                    Err(error) => {
                        let error = format!("{error:#}");
                        findings.push(inspect::Finding {
                            severity: "warning",
                            item: None,
                            message: format!("could not compare the edit with the caption script: {error}"),
                            fix: "Check the audio sources and local Whisper installation, then run verify again.".into(),
                        });
                        json!({ "error": error })
                    }
                }
            });
            let mut issues: Vec<_> = problems.iter().map(|problem| json!({
                "ruleId": "project-structure", "severity": "error", "description": problem,
                "suggestion": "Correct the saved project or apply a valid timeline.",
            })).collect();
            issues.extend(findings.iter().map(|finding| json!({
                "ruleId": "timeline-lint", "severity": finding.severity, "description": finding.message,
                "itemIds": finding.item.iter().collect::<Vec<_>>(), "suggestion": finding.fix,
            })));
            let errors = problems.len() + findings.iter().filter(|f| f.severity == "error").count();
            let warnings = findings.iter().filter(|f| f.severity == "warning").count();
            let mut verified = json!({
                "ok": errors == 0, "id": p.id, "errors": errors, "warnings": warnings, "issues": issues,
                "problems": problems, "findings": findings, "unsupported": unsupported, "revision": revision,
                "joins": report.joins, "join_check_errors": report.join_check_errors,
                "fixed_joins": repairs.fixed, "healed_joins": repairs.healed, "faded_joins": repairs.faded,
                "skipped_joins": repairs.skipped,
                "picture_flashes": flashes, "fixed_picture_flashes": repairs.fixed_picture_flashes,
                "duration_before": duration_before.secs(), "duration": p.duration().secs(),
                "ripple_seconds": (p.duration() - duration_before).secs(),
            });
            if range.is_some() || options.no_retakes {
                verified["scope"] = json!({
                    "from_time": range.as_ref().map(|range| range.start.secs()),
                    "to_time": options.window.to_time,
                    "retakes": !options.no_retakes,
                });
            }
            if let Some(script) = script {
                verified["script_diff"] = script;
            }
            mcp_worker::verify_stage(3);
            Ok(verified)
        }
        Cmd::Edit { project, ops, dry_run, expect_rev } => {
            let text = if ops.as_os_str() == "-" {
                let mut s = String::new();
                std::io::Read::read_to_string(&mut std::io::stdin(), &mut s)?;
                s
            } else {
                std::fs::read_to_string(&ops).with_context(|| format!("read {}", ops.display()))?
            };
            let list: Vec<plastic_core::ops::Op> = serde_json::from_str(&text).context("ops must be a JSON array of edit ops")?;
            let (before, rev) = load_at(&project, expect_rev.as_deref())?;
            let mut p = before.clone();
            let mut selected = Vec::new();
            for (n, op) in list.iter().enumerate() {
                selected.push(plastic_core::ops::apply(&mut p, op).with_context(|| format!("op {n}"))?);
            }
            graphic_gate::require_clean(Some(&before), &p, &project, "not edited, the project is unchanged")?;
            if !dry_run {
                save_timeline(&p, &project, &format!("edit ({} ops)", list.len()), &rev)?;
            }
            Ok(json!({ "applied": list.len(), "saved": !dry_run, "selected": selected, "duration": p.duration().secs(), "items": p.item_count() }))
        }
        Cmd::Open { project, at, focus } => agent_cli::open_and_wait(&project, at, focus),
        Cmd::VerifyOriginals { project } => {
            let p = Project::load(&project)?;
            let prov = p.provenance.context("project has no import provenance")?;
            let mut changed = Vec::new();
            for (path, want) in &prov.hashes {
                let got = if want.starts_with("size=") {
                    let meta = std::fs::metadata(path).with_context(|| format!("stat {}", path.display()))?;
                    let mtime = meta.modified().with_context(|| format!("mtime {}", path.display()))?.duration_since(UNIX_EPOCH)?.as_secs();
                    format!("size={} mtime={mtime}", meta.len())
                } else {
                    hex::encode(Sha256::digest(std::fs::read(path).with_context(|| format!("read {}", path.display()))?))
                };
                if &got != want {
                    changed.push(path.clone());
                }
            }
            if !changed.is_empty() {
                bail!("changed since import: {changed:?}");
            }
            Ok(json!({ "checked": prov.hashes.len(), "changed": 0 }))
        }
    }
}

fn preview_result(status: std::process::ExitStatus) -> Result<serde_json::Value> {
    anyhow::ensure!(status.success(), "plastic-preview exited with {status}");
    Ok(json!({ "exit": status.code() }))
}

fn frame_at_seconds(seconds: f64, fps: u32) -> Result<u64> {
    Ok(checked_seconds(seconds)?.frame_ceil(fps))
}

fn render_range(p: &Project, from: Option<f64>, to: Option<f64>, fps: Option<u32>) -> Result<(u32, std::ops::Range<u64>)> {
    if let Some(fps) = fps {
        ensure!(EXPORT_RATE_OVERRIDES.contains(&fps), "fps {fps} is not one of 24, 25, 30, 50, 60");
    }
    let fps = fps.unwrap_or(p.canvas.fps);
    let frames = plastic_render::delivery::video_frames(p.duration(),
        from.map(checked_seconds).transpose()?, to.map(checked_seconds).transpose()?, fps);
    Ok((fps, frames))
}

/// Seconds as flicks, for a time given on the command line.
fn checked_seconds(seconds: f64) -> Result<Time> {
    Time::try_from_secs(seconds)
        .filter(|_| seconds >= 0.0)
        .context("time must be finite, nonnegative, and representable in flicks")
}

fn ensure_audio(p: &Project) -> Result<()> {
    if plastic_core::plan::audio_segments_with_solo(p).is_empty() {
        bail!("project has no audible audio segments");
    }
    Ok(())
}

fn validate_jumpcut_options(silence_db: f32, min_silence: f32, pad: f64) -> Result<()> {
    if !silence_db.is_finite() {
        bail!("silence threshold must be finite");
    }
    if !min_silence.is_finite() || min_silence <= 0.0 {
        bail!("minimum silence must be finite and positive");
    }
    if !pad.is_finite() || pad < 0.0 {
        bail!("silence padding must be finite and non-negative");
    }
    Ok(())
}

/// Saves with history, only if project.json is still at revision `rev` (from `Project::load_revision`):
/// a write by the editor or another command since then makes this fail instead of being lost.
fn save(p: &Project, project: &Path, label: &str, rev: &str) -> Result<()> {
    plastic_core::history::save_with_history_if_revision(p, project, label, Some(rev)).with_context(|| format!("save {label} project"))?;
    Ok(())
}

/// `save` that also publishes transcript.json under the same lock, after the guarded save succeeds: a command that
/// lost the revision check leaves the timeline and the transcript as they were.
#[cfg(test)]
fn save_with_transcript(p: &Project, project: &Path, label: &str, rev: &str, transcript: &[u8]) -> Result<()> {
    if project.join("transcript.json").is_dir() {
        bail!("cannot replace transcript: {} is a directory", project.join("transcript.json").display());
    }
    plastic_core::history::save_with_history_and_file(p, project, label, Some(rev), Some(("transcript.json", transcript))).with_context(|| format!("save {label} project"))?;
    Ok(())
}

/// `save` for an edit that moves timeline time, so a legacy timeline-time transcript goes stale.
fn save_timeline(p: &Project, project: &Path, label: &str, rev: &str) -> Result<String> {
    let saved = plastic_core::history::save_timeline_if_revision(p, project, label, rev)
        .with_context(|| format!("save {label} project"))?;
    if saved { revision_for_project(p) } else { Ok(rev.to_string()) }
}

/// The stem track for a source track's state [visible, muted, locked, solo]: an existing one with that name and state,
/// or a new one.
fn separated_stem_track(p: &mut Project, name: &str, [visible, muted, locked, solo]: [bool; 4]) -> Result<String> {
    use plastic_core::model::TrackKind;
    if let Some(t) = p.tracks.iter().find(|t| t.kind == TrackKind::Audio && t.name == name && [t.visible, t.muted, t.locked, t.solo] == [visible, muted, locked, solo]) {
        return Ok(t.id.clone());
    }
    let base = name.to_lowercase().replace(' ', "-");
    let id = (1..).map(|n| if n == 1 { base.clone() } else { format!("{base}-{n}") }).find(|id| !p.tracks.iter().any(|t| &t.id == id)).unwrap_or_default();
    plastic_core::ops::apply(p, &plastic_core::ops::Op::AddTrack { id: id.clone(), name: name.into(), kind: TrackKind::Audio, index: usize::MAX })?;
    let t = p.tracks.iter_mut().find(|t| t.id == id).context("added stem track")?;
    (t.visible, t.muted, t.locked, t.solo) = (visible, muted, locked, solo);
    Ok(id)
}

/// The stem item that plays the same span of the stem as `clip` plays of its source, or None if the stem has no audio
/// there. A reverse clip plays back from its explicit source end, not from the end of the stem.
fn separated_stem_item(clip: &plastic_core::model::Item, media: &str, label: &str, src_in: Time, gain: plastic_core::model::Gain, speed: plastic_core::model::Speed, stem_len: Time) -> Option<plastic_core::model::Item> {
    let rate = f64::from(speed.constant(&clip.id).ok()?).max(1e-6);
    let source_end = if speed.reverse { speed.source_end.unwrap_or(src_in + secs_to_time((clip.end - clip.start).secs() * rate)).min(stem_len) } else { stem_len };
    let end = clip.end.min(clip.start + secs_to_time(((source_end - src_in).secs() / rate).max(0.0)));
    (end > clip.start).then(|| plastic_core::model::Item { id: format!("{}-{label}", clip.id), name: format!("{} ({label})", clip.name), start: clip.start, end, content: plastic_core::model::Content::Audio { media: media.into(), src_in, gain, speed }, hidden: clip.hidden, z_index: 0.0, unsupported: Default::default() })
}

fn publish_stem(p: &Project, project: &Path, path: &Path, base: &str) -> Result<(String, PathBuf)> {
    anyhow::ensure!(Path::new(base).file_name() == Some(std::ffi::OsStr::new(base)),
        "media ID cannot be used as a stem filename: {base}");
    for n in 1.. {
        let id = if n == 1 { base.into() } else { format!("{base}-{n}") };
        if p.media.contains_key(&id) { continue; }
        let rel = Path::new("media").join(format!("{id}.wav"));
        let dest = project.join(&rel);
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&dest) {
            Ok(_) => {
                if let Err(e) = move_to_reserved(path, &dest) {
                    let _ = std::fs::remove_file(&dest);
                    return Err(e).with_context(|| format!("publish stem {}", path.display()));
                }
                return Ok((id, rel));
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e).with_context(|| format!("publish stem {}", path.display())),
        }
    }
    bail!("no free media id for {base}")
}

#[derive(Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
enum VoiceEngine { Say, Elevenlabs }

#[derive(clap::Args, Clone)]
struct VoiceEngineArgs {
    /// `say` uses macOS voices; `elevenlabs` uses ELEVENLABS_API_KEY or the Keychain item elevenlabs-api-key.
    #[arg(long, value_enum, default_value = "say")]
    engine: VoiceEngine,
    /// ElevenLabs model, e.g. eleven_multilingual_v2 (default), eleven_v3 (reads [excited]-style tags) or eleven_flash_v2_5.
    #[arg(long)]
    model: Option<String>,
    /// ElevenLabs delivery speed, 0.7 to 1.2.
    #[arg(long)]
    speed: Option<f64>,
    /// ElevenLabs stability, 0 to 1; lower is more expressive.
    #[arg(long)]
    stability: Option<f64>,
    /// ElevenLabs style exaggeration, 0 to 1.
    #[arg(long)]
    style: Option<f64>,
}

struct TempDir(PathBuf);

struct StagedMattes {
    dir: TempDir,
    outputs: Vec<PathBuf>,
}

impl StagedMattes {
    fn new() -> Result<Self> {
        Ok(Self { dir: TempDir::new()?, outputs: Vec::new() })
    }

    fn publish(self, project: &Path) -> Result<PendingFiles> {
        let mut files = PendingFiles::default();
        if self.outputs.is_empty() {
            return Ok(files);
        }
        plastic_core::history::with_asset_write(project, || {
            std::fs::create_dir_all(project.join("mattes"))?;
            for src in &self.outputs {
                let dest = project.join("mattes").join(src.file_name().context("matte filename")?);
                std::fs::File::create_new(&dest).with_context(|| format!("reserve {}", dest.display()))?;
                files.0.push(dest.clone());
                move_to_reserved(src, &dest).with_context(|| format!("publish {}", dest.display()))?;
            }
            Ok(())
        })?;
        Ok(files)
    }
}

fn move_to_reserved(src: &Path, dst: &Path) -> std::io::Result<()> {
    match std::fs::rename(src, dst) {
        Err(e) if e.kind() == std::io::ErrorKind::CrossesDevices => std::fs::copy(src, dst).map(|_| ()),
        result => result,
    }
}

#[derive(Default)]
struct PendingFiles(Vec<PathBuf>);

impl PendingFiles {
    fn keep(mut self) {
        self.0.clear();
    }
}

fn keep_pending_after_commit<T>(files: PendingFiles, result: Result<T>) -> Result<T> {
    match result {
        Ok(value) => {
            files.keep();
            Ok(value)
        }
        Err(error) if plastic_core::history::is_post_commit_error(&error) => {
            files.keep();
            Err(error)
        }
        Err(error) => Err(error),
    }
}

impl Drop for PendingFiles {
    fn drop(&mut self) {
        for path in &self.0 {
            let _ = std::fs::remove_file(path);
        }
    }
}

impl TempDir {
    fn new() -> Result<Self> {
        Self::new_in(&std::env::temp_dir())
    }

    fn new_in(root: &Path) -> Result<Self> {
        use std::os::unix::fs::DirBuilderExt;
        for _ in 0..10 {
            let path = root.join(format!("plastic-cli-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()));
            match std::fs::DirBuilder::new().mode(0o700).create(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e).with_context(|| format!("create temp dir {}", path.display())),
            }
        }
        bail!("could not create unique temp dir in {}", root.display())
    }

    fn keep(mut self) {
        self.0.clear();
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        if !self.0.as_os_str().is_empty() {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

/// Mixes the project's audio to a unique temporary WAV in timeline time.
fn mix_project(p: &Project, dir: &Path) -> Result<(TempDir, PathBuf)> {
    mix_segments(p, dir, &plastic_core::plan::audio_segments_with_solo(p), plastic_core::plan::sample_count(p))
}

fn mix_segments(p: &Project, dir: &Path, segs: &[plastic_core::plan::AudioSeg], total: u64) -> Result<(TempDir, PathBuf)> {
    let tmp = TempDir::new()?;
    let wav = tmp.0.join("mix.wav");
    let media_path = |m: &str| p.media_path(dir, m);
    plastic_media::audio::mix_to_wav(segs, &media_path, total, p.canvas.sample_rate, &wav, &mut |_| {}, &plastic_media::cancel::Cancel::new()).context("mix project audio")?;
    Ok((tmp, wav))
}

fn secs_to_time(s: f64) -> Time {
    Time::from_secs_ms(s)
}

fn new_project(video: &Path, out: &Path) -> Result<Project> {
    use plastic_core::model::*;
    use std::collections::BTreeMap;
    let info = plastic_media::probe::probe(video)?;
    let v = info.video.context("not a video file")?;
    let fps = [24, 30, 60].into_iter().find(|&f| f as f64 >= v.avg_fps - 0.1).unwrap_or(60);
    let duration = secs_to_time(info.duration);
    let abs = std::fs::canonicalize(video).with_context(|| format!("resolve video {}", video.display()))?;
    let name = abs.file_stem().map_or("Untitled".into(), |s| s.to_string_lossy().into_owned());
    let mut media = BTreeMap::new();
    media.insert("source".to_string(), Media {
        name: abs.file_name().map_or(String::new(), |s| s.to_string_lossy().into_owned()),
        path: abs.clone(),
        kind: MediaKind::Video { width: v.width, height: v.height, duration, has_audio: info.audio.is_some() },
    });
    let track = |id: &str, kind, items| Track { unsupported: Default::default(), id: id.into(), name: id.into(), kind, visible: true, muted: false, items, locked: Default::default(), solo: Default::default(), };
    let clip = Item {
        id: "clip".into(),
        name: name.clone(),
        start: Time::ZERO,
        end: duration,
        content: Content::Video { audio_source: None, media: "source".into(), src_in: Time::ZERO, audio: info.audio.as_ref().map(|_| Gain::UNITY), look: Look::default(), speed: Default::default(), },
        unsupported: BTreeMap::new(), hidden: Default::default(), z_index: Default::default(), };
    let even = |n: u32| n & !1;
    let p = Project {
        id: format!("{:x}", std::time::SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()),
        name,
        canvas: Canvas { width: even(v.width), height: even(v.height), fps, sample_rate: 48_000 },
        media,
        tracks: vec![track("Captions", TrackKind::Caption, vec![]), track("Video", TrackKind::Video, vec![clip])],
        provenance: None, markers: Default::default(), };
    p.save_new(out).context("save new project")?;
    Ok(p)
}

/// Fast PNG write for throwaway scratch images read once by a helper tool and deleted.
fn write_temp_png(path: &Path, w: u32, h: u32, rgba: &[u8]) -> Result<()> {
    let expected = (w as usize).checked_mul(h as usize).and_then(|n| n.checked_mul(4));
    if w == 0 || h == 0 || expected != Some(rgba.len()) {
        bail!("invalid RGBA dimensions for {}", path.display());
    }
    let file = std::fs::File::create(path).with_context(|| format!("create {}", path.display()))?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_compression(png::Compression::Fast);
    let mut writer = enc.write_header().with_context(|| format!("write PNG header {}", path.display()))?;
    writer.write_image_data(rgba).with_context(|| format!("write PNG pixels {}", path.display()))?;
    writer.finish().with_context(|| format!("finish PNG {}", path.display()))?;
    Ok(())
}

/// Level 4 takes less than half the time of the usual 6. It makes video frames about 5% larger, but smooth
/// gradients up to 60%, so compare both on a few rows first.
fn png_level(w: u32, h: u32, rgba: &[u8]) -> u8 {
    let (row, h) = (w as usize * 4, h as usize);
    let rows = h.min(12);
    let sample: Vec<u8> = (0..4).flat_map(|n| {
        let y = (h - rows) * (2 * n + 1) / 8;
        &rgba[y * row..(y + rows) * row]
    }).copied().collect();
    let size = |level| -> Result<usize, png::EncodingError> {
        let mut out = Vec::new();
        let mut enc = png::Encoder::new(&mut out, w, 4 * rows as u32);
        enc.set_color(png::ColorType::Rgba);
        enc.set_deflate_compression(png::DeflateCompression::Level(level));
        enc.write_header()?.write_image_data(&sample)?;
        Ok(out.len())
    };
    match (size(4), size(6)) {
        (Ok(quick), Ok(usual)) if quick * 10 <= usual * 11 => 4,
        _ => 6,
    }
}

fn write_png(path: &Path, w: u32, h: u32, rgba: &[u8]) -> Result<()> {
    static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);
    let expected = (w as usize).checked_mul(h as usize).and_then(|n| n.checked_mul(4));
    if w == 0 || h == 0 || expected != Some(rgba.len()) {
        bail!("invalid RGBA dimensions for {}", path.display());
    }
    let (tmp, mut file) = loop {
        let id = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let mut name = path.as_os_str().to_os_string();
        name.push(format!(".{}.{id}.tmp", std::process::id()));
        let tmp = PathBuf::from(name);
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp) {
            Ok(file) => break (tmp, file),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e).with_context(|| format!("create {}", tmp.display())),
        }
    };
    let result = (|| {
        let mut enc = png::Encoder::new(&mut file, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_deflate_compression(png::DeflateCompression::Level(png_level(w, h, rgba)));
        let mut writer = enc.write_header().with_context(|| format!("write PNG header {}", tmp.display()))?;
        writer.write_image_data(rgba).with_context(|| format!("write PNG pixels {}", tmp.display()))?;
        writer.finish().with_context(|| format!("finish PNG {}", tmp.display()))?;
        file.sync_all().with_context(|| format!("sync {}", tmp.display()))?;
        std::fs::rename(&tmp, path).with_context(|| format!("publish PNG {}", path.display()))
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use plastic_core::model::Canvas;
    use std::collections::BTreeMap;

    fn test_dir(name: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("plastic-cli-{name}-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn typed_times_land_on_60_fps_frames() {
        for frame in [1, 89, 107] {
            assert_eq!(checked_seconds(frame as f64 / 60.).unwrap(), Time::of_frame(frame, 60));
        }
        assert_eq!(checked_seconds(0.1 + 0.2).unwrap(), Time::from_millis(300));
        for bad in [-0.001, f64::NAN, f64::INFINITY, 1e30] {
            assert!(checked_seconds(bad).is_err(), "{bad}");
        }

        // add_media_cmd and restrict_to_ranges keep full precision instead of rounding to ms.
        let dir = TempDir::new().unwrap();
        let project = dir.0.join("exact.plastic");
        agent_cli::project(agent_cli::ProjectCmd::Create {
            name: "Exact".into(), out: Some(project.clone()), open: false, focus: false,
            width: Some(64), height: Some(64), fps: Some(60),
        }).unwrap();
        let still = dir.0.join("dot.png");
        write_png(&still, 2, 2, &[255; 16]).unwrap();
        add_media_cmd(&project, &still, None, Some("video".into()), 1.0 / 60.0, 2.0 / 60.0).unwrap();
        let saved = Project::load(&project).unwrap();
        let placed = &saved.tracks.iter().find(|t| t.name.eq_ignore_ascii_case("video")).unwrap().items[0];
        assert_eq!(placed.start, Time::of_frame(1, 60));
        assert_eq!(placed.end, Time::of_frame(3, 60));

        let mut p = saved;
        p.tracks[0].items.push(plastic_core::model::Item {
            id: "v".into(), name: "v".into(), start: Time::ZERO, end: Time::of_frame(120, 60),
            content: plastic_core::model::Content::Video {
                media: "m".into(), src_in: Time::ZERO, audio: None, audio_source: None,
                look: Default::default(), speed: Default::default(),
            },
            hidden: false, z_index: 0.0, unsupported: Default::default(),
        });
        let clipped = restrict_to_ranges(&p, vec![("v", Time::ZERO, Time::of_frame(120, 60))], &[(1.0 / 60.0, 5.0 / 60.0)]);
        assert_eq!(clipped, vec![("v".into(), Time::of_frame(1, 60), Time::of_frame(5, 60))]);
    }

    #[test]
    fn asset_arg_reads_matte() {
        let (name, target, asset) = parse_asset_arg("walker=clip.mp4,in=2.5,loop,matte").unwrap();
        assert_eq!((name.as_str(), target), ("walker", "clip.mp4"));
        assert_eq!(asset.with_media("m"), plastic_core::model::AssetRef::new("m", 2.5, true).with_matte(true));
        assert!(!parse_asset_arg("walker=clip.mp4").unwrap().2.matte());
    }

    #[test]
    fn transcript_follows_moved_and_sped_up_audio() {
        use plastic_core::model::{Content, Gain, Item, Media, MediaKind, Speed, Track, TrackKind};
        let mut p = Project { id: "p".into(), name: "p".into(),
            canvas: Canvas { width: 16, height: 16, fps: 60, sample_rate: 48_000 },
            media: BTreeMap::new(), tracks: vec![], provenance: None, markers: Default::default(), };
        p.media.insert("v".into(), Media { name: "v".into(), path: "/v.wav".into(), kind: MediaKind::Audio { duration: Time::from_millis(500_000) } });
        let clip = |start: i64, rate: f32| Item { id: "a".into(), name: "a".into(), start: Time::from_millis(start), end: Time::from_millis(start + 5_000),
            content: Content::Audio { media: "v".into(), src_in: Time::from_millis(100_000), gain: Gain::UNITY, speed: Speed { rate, reverse: false, source_end: None, ..Default::default() } },
            hidden: false, z_index: 0.0, unsupported: BTreeMap::new() };
        p.tracks.push(Track { unsupported: Default::default(), id: "t".into(), name: "t".into(), kind: TrackKind::Audio, visible: true, muted: false, items: vec![clip(5_000, 1.0)], locked: Default::default(), solo: Default::default(), });
        let heard = [anchor_word(&audible(&p), &BTreeMap::new(), &BTreeMap::new(), p.canvas.sample_rate, &plastic_media::whisper::SpokenWord {
            text: "hi".into(), start: 6.0, end: 6.5,
        })];
        assert_eq!((heard[0].media.as_deref(), heard[0].src), (Some("v"), Some((101.0, 101.5))));
        p.tracks[0].items[0] = clip(20_000, 1.0);
        let now = current_words(&p, &heard);
        assert_eq!((now[0].start, now[0].end), (21.0, 21.5));
        p.tracks[0].items[0] = clip(0, 2.0);
        assert_eq!(current_words(&p, &heard)[0].start, 0.5);
        p.tracks[0].items.clear();
        assert!(current_words(&p, &heard).is_empty(), "words whose audio was cut away are dropped");
    }

    #[test]
    fn voice_track_accepts_a_name_and_creates_a_missing_one() {
        use plastic_core::model::TrackKind;
        use plastic_core::ops::{Op, apply};
        let mut p = Project { id: "p".into(), name: "p".into(),
            canvas: Canvas { width: 16, height: 16, fps: 30, sample_rate: 48_000 },
            media: BTreeMap::new(), tracks: vec![], provenance: None, markers: Default::default(), };
        assert_eq!(narration_track(&mut p, "Narration".into(), false).unwrap(), "narration");
        assert_eq!(narration_track(&mut p, "narration".into(), true).unwrap(), "narration");
        assert_eq!(narration_track(&mut p, " Hook VO ".into(), true).unwrap(), "hook-vo");
        assert_eq!(p.tracks.iter().find(|t| t.id == "hook-vo").unwrap().name, "Hook VO");
        assert_eq!(narration_track(&mut p, "(Lead VO!)".into(), true).unwrap(), "lead-vo");
        assert_eq!(p.tracks.len(), 3);

        apply(&mut p, &Op::AddTrack { id: "video-1".into(), name: "Video".into(), kind: TrackKind::Video, index: 0 }).unwrap();
        apply(&mut p, &Op::AddTrack { id: "hook".into(), name: "Hook Video".into(), kind: TrackKind::Video, index: 0 }).unwrap();
        apply(&mut p, &Op::AddTrack { id: "hook-audio".into(), name: "Hook".into(), kind: TrackKind::Audio, index: usize::MAX }).unwrap();

        assert_eq!(narration_track(&mut p, "hook".into(), true).unwrap(), "hook-audio");
        assert!(narration_track(&mut p, "video-1".into(), true).is_err());
        assert!(narration_track(&mut p, "   ".into(), true).is_err());

        let dir = test_dir("voice-precheck");
        p.save(&dir).unwrap();
        let el = VoiceEngineArgs { engine: VoiceEngine::Elevenlabs, model: None, speed: None, stability: None, style: None };
        for (at, track, expected) in [
            (-1.0, None, "--at must be finite and nonnegative"),
            (f64::NAN, None, "--at must be finite and nonnegative"),
            (0.0, Some("video-1"), "is not an audio track"),
            (0.0, Some("   "), "--track must not be empty"),
        ] {
            let err = voice_cmd(&dir, "hi", at, None, track.map(str::to_owned), false, &el).unwrap_err().to_string();
            assert!(err.contains(expected), "expected {expected:?}, got {err:?}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn narration_volume_accounts_for_mono_headroom_and_invalid_readings() {
        use plastic_media::loudness::Loudness;
        let reading = |integrated_lufs, true_peak_dbtp, max_volume_db| Loudness {
            integrated_lufs,
            true_peak_dbtp,
            range_lu: 0.0,
            mean_volume_db: integrated_lufs,
            max_volume_db,
        };
        assert_eq!(narration_volume(&reading(-23.0103, -6.0, -6.0), true), 100);
        assert_eq!(narration_volume(&reading(-20.0, -6.0, -6.0), true), 71);
        assert_eq!(narration_volume(&reading(-70.0, f64::NEG_INFINITY, f64::NEG_INFINITY), true), 100);
        assert_eq!(narration_volume(&reading(-70.0, -6.0, -6.0), true), 100);
        assert_eq!(narration_volume(&reading(f64::NAN, -6.0, -6.0), true), 100);
        assert_eq!(narration_volume(&reading(-23.0, f64::NAN, -6.0), true), 100);

        let peak_limited = narration_volume(&reading(-30.0, -4.0, -4.0), true);
        assert_eq!(peak_limited, 141);
        assert!(-4.0 + 20.0 * (f64::from(peak_limited) / 100.0).log10() <= -1.0);

        let tight_peak = narration_volume(&reading(-30.0, -4.02, -4.02), true);
        assert_eq!(tight_peak, 141);
        assert!(-4.02 + 20.0 * (f64::from(tight_peak) / 100.0).log10() <= -1.0);
    }

    #[test]
    fn source_checks_and_revision_guard() {
        let dir = test_dir("source");
        let p = Project { id: "p".into(), name: "p".into(),
            canvas: Canvas { width: 16, height: 16, fps: 60, sample_rate: 48_000 },
            media: BTreeMap::new(), tracks: vec![], provenance: None, markers: Default::default(), };
        p.save(&dir).unwrap();
        let rev = revision_of(&dir).unwrap();
        assert!(load_at(&dir, Some(&rev)).is_ok());
        assert!(load_at(&dir, Some("000000000000")).is_err());
        let text = std::fs::read_to_string(dir.join("project.json")).unwrap();
        let (_, problems) = parse_source(&text, &dir).unwrap();
        assert!(problems.is_empty());
        let source_print = json!({"revision": revision_of(&dir).unwrap(), "project": p});
        assert!(parse_source(&source_print.to_string(), &dir).is_ok());
        let mut future_source_print = source_print;
        future_source_print["required_features"] = json!(["future-native-look-v2"]);
        assert!(parse_source(&future_source_print.to_string(), &dir).is_err());
        let before = std::fs::read(dir.join("project.json")).unwrap();
        let source_file = dir.join("future-wrapper.json");
        std::fs::write(&source_file, future_source_print.to_string()).unwrap();
        assert!(run(Cmd::Source { cmd: SourceCmd::Apply {
            project: dir.clone(), file: source_file, expect_rev: Some(rev), eval: false, prefer: "file".into(),
        }}).is_err());
        assert_eq!(std::fs::read(dir.join("project.json")).unwrap(), before);
        let mut future_envelope: serde_json::Value = serde_json::from_str(&text).unwrap();
        future_envelope["format"] = json!("future-project");
        assert!(parse_source(&serde_json::to_string(&future_envelope).unwrap(), &dir).is_err());
        let mut future_canvas = future_envelope;
        future_canvas["format"] = json!(plastic_core::model::FORMAT);
        future_canvas["project"]["canvas"]["future_view"] = json!({"mode":"stereo"});
        assert!(parse_source(&serde_json::to_string(&future_canvas).unwrap(), &dir).is_err());
        assert!(parse_source("{\"nope\": 1}", &dir).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn reframe_covers_the_new_frame_and_keeps_placed_items() {
        use plastic_core::model::{Content, Item, Look, Media, MediaKind, Track, TrackKind, Transform};
        let mut p = Project { id: "p".into(), name: "p".into(),
            canvas: Canvas { width: 1920, height: 1080, fps: 30, sample_rate: 48_000 },
            media: BTreeMap::new(), tracks: vec![], provenance: None, markers: Default::default(), };
        p.media.insert("v".into(), Media { name: "v".into(), path: "/v.mov".into(), kind: MediaKind::Video { width: 1920, height: 1080, duration: Time::from_millis(1000), has_audio: false } });
        let clip = |id: &str, look: Look| Item { id: id.into(), name: id.into(), start: Time::ZERO, end: Time::from_millis(1000),
            content: Content::Video { audio_source: None, media: "v".into(), src_in: Time::ZERO, audio: None, look, speed: Default::default() },
            hidden: false, z_index: 0.0, unsupported: BTreeMap::new() };
        let placed = Look { transform: Transform { x: 100.0, ..Default::default() }, ..Default::default() };
        p.tracks.push(Track { unsupported: Default::default(), id: "top".into(), name: "top".into(), kind: TrackKind::Video, visible: true, muted: false, items: vec![clip("pip", Look::default())], locked: Default::default(), solo: Default::default(), });
        p.tracks.push(Track { unsupported: Default::default(), id: "bg".into(), name: "bg".into(), kind: TrackKind::Video, visible: true, muted: false, items: vec![clip("full", Look::default()), clip("moved", placed)], locked: Default::default(), solo: Default::default(), });
        reframe(&mut p, "9:16").unwrap();
        assert_eq!((p.canvas.width, p.canvas.height), (1080, 1920));
        let scale = |t: usize, i: usize| match &p.tracks[t].items[i].content { Content::Video { look, .. } => look.transform.scale, _ => 0.0 };
        // contain = min(1080/1920, 1920/1080) = 0.5625; cover = 1.7778; scale = cover / contain = 3.1605
        assert!((scale(1, 0) - 3.160_494).abs() < 1e-4, "{}", scale(1, 0));
        assert_eq!(scale(1, 1), 1.0);
        assert_eq!(scale(0, 0), 1.0);
        assert!(reframe(&mut p, "2:1").is_err());
    }

    #[test]
    fn reframe_landscape_follows_multiple_slots_and_undo_restores_authored_motion() {
        use plastic_core::layout::{Binding, Frame, Preset};
        use plastic_core::model::{Canvas, Content, Item, KeyProp, Keyframe, KeyframeTrack, Look, Media, MediaKind, Track, TrackKind};
        let dir = test_dir("reframe-motion");
        let item = |id: &str, start, end, content| Item {
            id: id.into(), name: id.into(), start: Time::from_millis(start), end: Time::from_millis(end),
            content, hidden: false, z_index: 0., unsupported: Default::default(),
        };
        let track = |id: &str, kind, items| Track {
            unsupported: Default::default(),
            id: id.into(), name: id.into(), kind, items, visible: true, muted: false, locked: false, solo: false,
        };
        let switch = |preset, slot_index| Content::LayoutSwitch { preset, slots: vec![Binding { slot_index, track_id: "camera".into() }] };
        let still = |look| Content::Image { media: "still".into(), look };
        let authored = Look { keyframes: vec![KeyframeTrack {
            property: KeyProp::X, ease_in_out: true,
            keyframes: vec![Keyframe { time: Time::ZERO, value: 15., ease: None }, Keyframe { time: Time::from_millis(1000), value: 20., ease: None }],
            repeat: None,
        }], ..Look::default() };
        let p = Project {
            id: "p".into(), name: "p".into(),
            canvas: Canvas { width: 1080, height: 1920, fps: 30, sample_rate: 48_000 },
            media: BTreeMap::from([("still".into(), Media { name: "portrait".into(), path: "/portrait.png".into(), kind: MediaKind::Image { width: 1080, height: 1920 } })]),
            tracks: vec![
                track("layout", TrackKind::Layout, vec![
                    item("first", 500, 1000, switch(Preset::SplitHorizontal, 0)),
                    item("second", 1500, 2000, switch(Preset::SplitVertical, 1)),
                ]),
                track("camera", TrackKind::Video, vec![
                    item("mixed", 0, 2500, still(Look::default())), item("animated", 2500, 3500, still(authored.clone())),
                ]),
            ],
            provenance: None, markers: Default::default(),
        };
        p.save(&dir).unwrap();
        let before = Project::load(&dir).unwrap();
        run(Cmd::Reframe { project: dir.clone(), aspect: "16:9".into(), out: None, track_subject: false, slot_track: None }).unwrap();
        let reframed = Project::load(&dir).unwrap();
        assert_eq!((reframed.canvas.width, reframed.canvas.height), (1920, 1080));
        let animated = plastic_core::plan::plan_at(&reframed, Time::from_millis(3000));
        assert_eq!(animated[0].look, Some(&authored));
        assert_eq!(plastic_core::motion::animate(animated[0].look.unwrap(), animated[0].local).x, 17.5);
        for (time, slot) in [(100, None), (500, Some([0., 0., 0.5, 1.])), (1000, None), (1500, Some([0., 0.5, 1., 0.5])), (2000, None)] {
            let t = Time::from_millis(time);
            let plan = plastic_core::plan::plan_at(&reframed, t);
            let layer = &plan[0];
            assert_eq!(Frame::at(&reframed, t).slot(layer.track_id).map(|s| s.0), slot);
            let scale = plastic_core::motion::animate(layer.look.unwrap(), layer.local).scale;
            let expected = if slot.is_some() { 1. } else { 3.160_494 };
            assert!((scale - expected).abs() < 1e-4, "{time}ms: {scale} != {expected}");
        }
        run(Cmd::Undo { project: dir.clone(), rev: None }).unwrap();
        let restored = Project::load(&dir).unwrap();
        std::fs::remove_dir_all(dir).unwrap();
        assert_eq!(restored, before);
    }

    #[test]
    fn grade_zero_is_a_true_no_op_for_existing_sliders_and_history() {
        use plastic_core::model::{ColorWork, Content, Item, Look, Media, MediaKind, Track, TrackKind};
        let dir = test_dir("grade-zero");
        let image = dir.join("swatch.png");
        write_png(&image, 32, 18, &vec![120; 32 * 18 * 4]).unwrap();
        let p = Project {
            id: "p".into(), name: "p".into(),
            canvas: Canvas { width: 32, height: 18, fps: 60, sample_rate: 48_000 },
            media: BTreeMap::from([("swatch".into(), Media {
                name: "swatch.png".into(), path: image, kind: MediaKind::Image { width: 32, height: 18 },
            })]),
            tracks: vec![Track {
                unsupported: Default::default(),
                id: "video".into(), name: "Video".into(), kind: TrackKind::Video,
                visible: true, muted: false,
                items: vec![Item {
                    id: "swatch".into(), name: "swatch".into(), start: Time::ZERO,
                    end: Time::from_millis(1000), content: Content::Image {
                        media: "swatch".into(), look: Look {
                            color: ColorWork { sliders: Some(plastic_core::color::Sliders { exposure: 0.4, ..Default::default() }), ..Default::default() },
                            ..Default::default()
                        },
                    }, hidden: false, z_index: 0.0, unsupported: Default::default(),
                }], locked: false, solo: false,
            }], provenance: None, markers: Default::default(),
        };
        p.save(&dir).unwrap();
        let before = std::fs::read(dir.join("project.json")).unwrap();

        let out = grade_cmd(&dir, "swatch", "missing-reference.png", None, 0.0, false).unwrap();

        assert_eq!(out["applied"], false);
        assert!((out["sliders"]["exposure"].as_f64().unwrap() - 0.4).abs() < 1e-6);
        assert_eq!(std::fs::read(dir.join("project.json")).unwrap(), before);
        assert!(plastic_core::history::list(&dir).unwrap().is_empty());
    }

    #[test]
    fn render_rejects_zero_fps_without_panicking() {
        let dir = test_dir("fps-zero");
        let p = Project { id: "p".into(), name: "p".into(),
            canvas: Canvas { width: 16, height: 16, fps: 60, sample_rate: 48_000 },
            media: BTreeMap::new(), tracks: vec![], provenance: None, markers: Default::default(), };
        p.save(&dir).unwrap();
        let result = run(Cmd::Render { project: dir.clone(), out: dir.join("out.mp4"),
            from: None, to: None, bitrate: 4, code_workers: 1, codec: "h264".into(),
            size: None, fps: Some(0), no_mattes: false, target_lufs: None, limiter_ceiling_dbtp: None, srt: false, srt_out: None, clean: false, delivery: Default::default() });
        assert!(result.unwrap_err().to_string().contains("fps"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn look_rejects_invalid_times_without_writing_frames() {
        let dir = test_dir("times");
        let p = Project { id: "p".into(), name: "p".into(),
            canvas: Canvas { width: 16, height: 16, fps: 60, sample_rate: 48_000 },
            media: BTreeMap::new(), tracks: vec![], provenance: None, markers: Default::default(), };
        p.save(&dir).unwrap();
        for at in [f64::NAN, f64::INFINITY, -1.0, 1e20] {
            let out = dir.join("frames");
            let result = run(Cmd::Look { project: dir.clone(), at: vec![at], fresh: false, out: Some(out.clone()), width: None, format: "png".into(), range: vec![], every: 0.5, sheet: None, stats: false, compare: false, reference: None, against: None, against_offset: 0.0, throwaway: false });
            assert!(result.is_err(), "invalid time {at} was accepted");
            assert!(!out.exists(), "invalid time created an output directory");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn invalid_png_preserves_existing_output() {
        let dir = test_dir("png");
        let out = dir.join("frame.png");
        std::fs::write(&out, b"existing output").unwrap();
        assert!(write_png(&out, 2, 2, &[255, 0, 0, 255]).is_err());
        assert_eq!(std::fs::read(&out).unwrap(), b"existing output");
        write_png(&out, 1, 1, &[255, 0, 0, 255]).unwrap();
        let bytes = std::fs::read(&out).unwrap();
        assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(&bytes[16..24], &[0, 0, 0, 1, 0, 0, 0, 1]);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn png_takes_the_quick_level_only_where_the_file_stays_small() {
        let dir = test_dir("png-level");
        let out = dir.join("frame.png");
        let (w, h) = (320u32, 180u32);
        let mut seed = 17u32;
        let video: Vec<u8> = (0..w * h * 4).map(|i| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            if i % 4 == 3 { 255 } else { 90 + (seed >> 27) as u8 }
        }).collect();
        let gradient: Vec<u8> = (0..w * h).flat_map(|i| {
            let step = (i.wrapping_mul(2654435761) >> 29) as u8;
            [(i % w / 2) as u8 + step, (i / w) as u8 + step, 90 + step, 255]
        }).collect();
        for (name, px, quick) in [("video", video, true), ("gradient", gradient, false)] {
            write_png(&out, w, h, &px).unwrap();
            let bytes = std::fs::read(&out).unwrap();
            let mut usual = Vec::new();
            let mut enc = png::Encoder::new(&mut usual, w, h);
            enc.set_color(png::ColorType::Rgba);
            enc.write_header().unwrap().write_image_data(&px).unwrap();
            assert_eq!(bytes != usual, quick, "{name}");
            assert!(bytes.len() * 5 <= usual.len() * 6, "{name}: {} against {} bytes", bytes.len(), usual.len());
            let mut reader = png::Decoder::new(std::io::Cursor::new(bytes)).read_info().unwrap();
            let mut decoded = vec![0; reader.output_buffer_size().unwrap()];
            reader.next_frame(&mut decoded).unwrap();
            assert_eq!(decoded, px, "{name}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn temp_png_decodes_losslessly_including_straight_alpha() {
        let dir = test_dir("temp-png");
        let fast = dir.join("fast.png");
        let slow = dir.join("slow.png");
        assert!(write_temp_png(&fast, 2, 2, &[1, 2, 3, 4]).is_err());
        let px = [255, 0, 0, 255, 10, 200, 30, 128, 0, 0, 255, 1, 250, 240, 230, 0];
        write_temp_png(&fast, 2, 2, &px).unwrap();
        write_png(&slow, 2, 2, &px).unwrap();
        let decode = |path: &Path| {
            let mut reader = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).unwrap())).read_info().unwrap();
            let mut buf = vec![0; reader.output_buffer_size().unwrap()];
            let info = reader.next_frame(&mut buf).unwrap();
            buf.truncate(info.buffer_size());
            buf
        };
        assert_eq!(decode(&fast), px);
        assert_eq!(decode(&fast), decode(&slow));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn open_propagates_preview_failure() {
        let status = std::process::Command::new("sh")
            .args(["-c", "exit 7"])
            .status()
            .unwrap();
        let error = preview_result(status).unwrap_err();
        assert!(format!("{error:#}").contains("plastic-preview exited with exit status: 7"));
    }
}

#[cfg(test)]
mod jumpcut_tests {
    use super::*;
    use plastic_core::model::{Canvas, Content, Gain, Item, Look, Media, MediaKind, Project, Track, TrackKind};
    use std::collections::BTreeMap;

    fn project_dir() -> PathBuf {
        static NEXT_DIR: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!("plastic-cli-test-{}-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos(), NEXT_DIR.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        std::fs::create_dir(&path).unwrap();
        path
    }

    #[test]
    fn tsx_source_edits_one_item_and_pending_blocks_render() {
        use plastic_core::model::{Content, Item, TextStyle, Track, TrackKind};
        let dir = project_dir();
        let mut p = empty_project();
        p.canvas = Canvas { width: 64, height: 36, fps: 30, sample_rate: 48_000 };
        let title = |id: &str, text: &str| Item { id: id.into(), name: id.into(), start: Time::ZERO, end: Time::from_millis(1000), content: Content::Text { text: text.into(), style: TextStyle::default(), look: Default::default() }, hidden: false, z_index: 0.0, unsupported: Default::default() };
        p.tracks.push(Track { unsupported: Default::default(), id: "titles".into(), name: "Titles".into(), kind: TrackKind::Video, visible: true, muted: false, items: vec![title("a", "Hello"), title("b", "World")], locked: Default::default(), solo: Default::default(), });
        p.save(&dir).unwrap();
        let printed = plastic_core::tsx::print(&p, &revision_of(&dir).unwrap());
        let file = dir.join("edit.tsx");
        std::fs::write(&file, printed.replacen("textContent=\"Hello\"", "textContent=\"Howdy\"", 1)).unwrap();
        let out = run(Cmd::Source { cmd: SourceCmd::Apply { project: dir.clone(), file: file.clone(), expect_rev: None, eval: false, prefer: "file".into() } }).unwrap();
        assert_eq!(out["ops"], json!(["updateItem a"]), "{out}");
        let now = Project::load(&dir).unwrap();
        let texts: Vec<_> = now.tracks[0].items.iter().map(|i| match &i.content { Content::Text { text, .. } => text.clone(), _ => String::new() }).collect();
        assert_eq!(texts, ["Howdy", "World"]);

        let printed = plastic_core::tsx::print(&now, &revision_of(&dir).unwrap());
        let placeholder = printed.replacen("muted={false}>", "muted={false}>\n      <code name=\"Lower third\" start={0.2} end={0.8} pending />", 1);
        std::fs::write(&file, placeholder).unwrap();
        let out = run(Cmd::Source { cmd: SourceCmd::Apply { project: dir.clone(), file, expect_rev: None, eval: false, prefer: "file".into() } }).unwrap();
        assert_eq!(out["pending"], 1, "{out}");
        let render = run(Cmd::Render { project: dir.clone(), out: dir.join("o.mp4"), from: None, to: None, bitrate: 4, code_workers: 1, codec: "h264".into(), size: None, fps: None, no_mattes: false, target_lufs: None, limiter_ceiling_dbtp: None, srt: false, srt_out: None, clean: false, delivery: Default::default() });
        assert!(render.unwrap_err().to_string().contains("pending"));
        assert!(!dir.join("o.mp4").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn verify_lint_rejects_nondeterministic_graphics() {
        use plastic_core::model::{Media, MediaKind};
        let mut p = empty_project();
        p.media.insert("bad".into(), Media { name: "bad".into(), path: PathBuf::new(), kind: MediaKind::Code { source: "export default function Graphic(_input) { return <div>{Date.now()}</div>; }".into(), width: 16, height: 16, assets: Default::default() } });
        p.media.insert("good".into(), Media { name: "good".into(), path: PathBuf::new(), kind: MediaKind::Code { source: "export default function Graphic({ time }) { return <div>{time}</div>; }".into(), width: 16, height: 16, assets: Default::default() } });
        let findings = graphic_gate::findings(&p, p.media.keys().map(String::as_str)).unwrap();
        assert_eq!(findings.len(), 1, "{findings:?}");
        assert!(findings[0].message.contains("graphic bad") && findings[0].message.contains("Date"), "{findings:?}");
    }

    #[test]
    fn source_apply_rechecks_revision_after_reading_input() {
        use std::io::Write;
        let dir = project_dir();
        let mut p = empty_project();
        p.name = "old".into();
        p.save(&dir).unwrap();
        let expect_rev = Some(revision_of(&dir).unwrap());
        let stale = serde_json::to_vec(&p).unwrap();
        let transcript = br#"[{"text":"hello","start":0.1,"end":0.2}]"#;
        std::fs::write(dir.join("transcript.json"), transcript).unwrap();
        let fifo = dir.join("source.fifo");
        assert!(std::process::Command::new("mkfifo").arg(&fifo).status().unwrap().success());
        let (project, file) = (dir.clone(), fifo.clone());
        let task = std::thread::spawn(move || run(Cmd::Source { cmd: SourceCmd::Apply { project, file, expect_rev, eval: false, prefer: "file".into() } }));
        // Opening the FIFO waits until the command has checked the revision and started reading its input.
        let mut writer = std::fs::File::create(&fifo).unwrap();
        p.name = "concurrent edit".into();
        p.save(&dir).unwrap();
        writer.write_all(&stale).unwrap();
        drop(writer);
        let result = task.join().unwrap();
        let name = Project::load(&dir).unwrap().name;
        let kept = std::fs::read(dir.join("transcript.json")).ok();
        let revs = dir.join(".revs").exists();
        let retry = dir.join("retry.json");
        std::fs::write(&retry, &stale).unwrap();
        run(Cmd::Source { cmd: SourceCmd::Apply { project: dir.clone(), file: retry, expect_rev: Some(revision_of(&dir).unwrap()), eval: false, prefer: "file".into() } }).unwrap();
        let retried = Project::load(&dir).unwrap().name;
        let invalidated = !dir.join("transcript.json").exists();
        std::fs::remove_dir_all(dir).unwrap();
        assert!(result.is_err(), "stale source replaced a concurrent save");
        assert_eq!(name, "concurrent edit");
        assert_eq!(kept.as_deref(), Some(&transcript[..]), "a rejected apply must keep the transcript");
        assert!(!revs, "a rejected apply recorded a revision");
        assert_eq!(retried, "old");
        assert!(invalidated, "source apply kept a stale timeline-time transcript");
    }

    #[test]
    fn edit_with_expect_rev_refuses_a_save_that_landed_while_reading_ops() {
        use std::io::Write;
        let dir = project_dir();
        let mut p = audio_project(&dir, "tone.wav", "sine=frequency=1000:sample_rate=48000:duration=1");
        p.save(&dir).unwrap();
        let expect_rev = Some(revision_of(&dir).unwrap());
        let fifo = dir.join("ops.fifo");
        assert!(std::process::Command::new("mkfifo").arg(&fifo).status().unwrap().success());
        let (project, ops) = (dir.clone(), fifo.clone());
        let task = std::thread::spawn(move || run(Cmd::Edit { project, ops, dry_run: false, expect_rev }));
        let mut writer = std::fs::File::create(&fifo).unwrap();
        p.name = "concurrent edit".into();
        p.save(&dir).unwrap();
        writer.write_all(br#"[{"op":"move","item":"audio","start":0}]"#).unwrap();
        drop(writer);
        let result = task.join().unwrap();
        let name = Project::load(&dir).unwrap().name;
        std::fs::remove_dir_all(dir).unwrap();
        assert!(result.is_err(), "ops written against an old revision were applied to a newer one");
        assert_eq!(name, "concurrent edit");
    }

    #[test]
    fn set_invalidates_legacy_transcript() {
        let dir = project_dir();
        let p = audio_project(&dir, "tone.wav", "sine=frequency=1000:sample_rate=48000:duration=1");
        p.save(&dir).unwrap();
        std::fs::write(dir.join("transcript.json"), br#"[{"text":"hello","start":0.1,"end":0.2}]"#).unwrap();
        run(Cmd::Set { project: dir.clone(), item: "audio".into(), patch: json!({"start": Time::from_millis(1000), "end": Time::from_millis(2000)}).to_string(), expect_rev: None }).unwrap();
        let exists = dir.join("transcript.json").exists();
        std::fs::remove_dir_all(dir).unwrap();
        assert!(!exists, "set kept words at timeline times the edit moved");
    }

    #[test]
    fn history_lookup_is_safe_for_concurrent_tsx_reads() {
        let dir = project_dir();
        let mut p = empty_project();
        p.save(&dir).unwrap();
        let revision = revision_of(&dir).unwrap();
        let old = p.name.clone();
        p.name = "new".into();
        plastic_core::history::save_with_history(&p, &dir, "new").unwrap();
        let gate = std::sync::Arc::new(std::sync::Barrier::new(8));
        let readers: Vec<_> = (0..8)
            .map(|_| {
                let (dir, revision, gate, old) = (dir.clone(), revision.clone(), gate.clone(), old.clone());
                std::thread::spawn(move || {
                    gate.wait();
                    (0..20).all(|_| project_at_revision(&dir, &revision).is_ok_and(|p| p.is_some_and(|p| p.name == old)))
                })
            })
            .collect();
        let results: Vec<bool> = readers.into_iter().map(|r| r.join().unwrap()).collect();
        let ok = !results.contains(&false);
        std::fs::remove_dir_all(dir).unwrap();
        assert!(ok, "concurrent reads of one history revision collided in a shared temp directory");
    }

    #[test]
    fn graphic_rejects_nonfinite_placement_without_saving() {
        let dir = project_dir();
        let p = empty_project();
        p.save(&dir).unwrap();
        let file = dir.join("graphic.tsx");
        std::fs::write(&file, "export default () => null").unwrap();
        let result = graphic_cmd(&dir, &file, f64::NAN, 1.0, None, &[]);
        let after = Project::load(&dir).unwrap();
        std::fs::remove_dir_all(dir).unwrap();
        assert!(result.is_err(), "NaN placement was silently coerced to zero");
        assert_eq!(after, p);
    }

    #[test]
    fn sound_rejects_unrepresentable_placement_without_writing() {
        let dir = project_dir();
        let p = empty_project();
        p.save(&dir).unwrap();
        let result = std::panic::catch_unwind(|| place_sound(&dir, "test", &[0.0; 96], 1e20, 100, "SFX", "test"));
        let media = dir.join("media").exists();
        let after = Project::load(&dir).unwrap();
        std::fs::remove_dir_all(dir).unwrap();
        assert!(result.is_ok_and(|r| r.is_err()), "an out-of-range --at was accepted");
        assert!(!media, "a rejected sound wrote media");
        assert_eq!(after, p);
    }

    fn speech(id: &str, start: f64, end: f64, src: f64, rate: f32) -> Item {
        Item {
            id: id.into(), name: id.into(), start: secs_to_time(start), end: secs_to_time(end),
            content: Content::Audio { media: "v".into(), src_in: secs_to_time(src), gain: Gain::UNITY, speed: plastic_core::model::Speed { rate, ..Default::default() } },
            hidden: false, z_index: 0.0, unsupported: BTreeMap::new(),
        }
    }

    fn speech_project(items: Vec<Item>) -> Project {
        let mut p = empty_project();
        p.tracks.push(Track { unsupported: Default::default(), id: "t".into(), name: "t".into(), kind: TrackKind::Audio, visible: true, muted: false, items, locked: false, solo: false });
        p
    }

    fn heard(text: &str, src: (f64, f64)) -> Heard {
        Heard { text: text.into(), start: 0.0, end: 0.0, media: Some("v".into()), src: Some(src), aligned: Vec::new() }
    }

    #[test]
    fn transcript_uses_the_matching_clip_rate_and_timeline_order() {
        let p = speech_project(vec![speech("first", 10.0, 11.0, 0.0, 1.0), speech("second", 0.0, 1.0, 5.0, 2.0)]);
        let words = current_words(&p, &[heard("later", (0.0, 0.5)), heard("earlier", (5.0, 5.5))]);
        let words: Vec<_> = words.iter().map(|w| (w.text.as_str(), w.start, w.end)).collect();
        assert_eq!(words, [("earlier", 0.0, 0.25), ("later", 10.0, 10.5)]);
    }

    #[test]
    fn transcript_does_not_extend_past_trimmed_audio() {
        let p = speech_project(vec![speech("clip", 0.0, 0.3, 0.0, 1.0)]);
        let words = current_words(&p, &[heard("trimmed", (0.1, 0.5))]);
        assert_eq!((words[0].start, words[0].end), (0.1, 0.3));
    }

    #[test]
    fn transcript_keeps_word_duration_across_a_continuous_split() {
        let p = speech_project(vec![speech("left", 0.0, 0.3, 0.0, 1.0), speech("right", 0.3, 1.0, 0.3, 1.0)]);
        let words = current_words(&p, &[heard("split", (0.1, 0.5))]);
        assert_eq!(words.iter().map(|w| (w.start, w.end)).collect::<Vec<_>>(), [(0.1, 0.5)]);
    }

    #[test]
    fn transcript_counts_coincident_aligned_stem_and_original_as_one_word() {
        let mut p = speech_project(vec![
            speech("original", 0.0, 1.0, 0.0, 1.0),
            speech("stem", 0.25, 0.75, 0.25, 1.0),
            speech("repeat", 0.5, 1.5, 0.0, 1.0),
        ]);
        let Content::Audio { media, .. } = &mut p.tracks[0].items[1].content else { unreachable!() };
        *media = "v-dialogue".into();
        let mut word = heard("one", (0.0, 1.0));
        word.aligned.push("v-dialogue".into());
        let words = current_words(&p, &[word]);
        assert_eq!(words.iter().map(|w| (w.start, w.end)).collect::<Vec<_>>(), [(0.0, 1.0), (0.5, 1.5)]);
    }

    #[test]
    fn transcript_mix_anchors_only_the_audible_word_before_a_source_cut() {
        use plastic_media::whisper::SpokenWord;
        let p = speech_project(vec![
            speech("first", 0.0, 0.5, 0.0, 1.0),
            speech("cut", 0.5, 1.0, 5.0, 1.0),
            speech("later", 2.0, 2.5, 0.5, 1.0),
        ]);
        let word = anchor_word(&audible(&p), &BTreeMap::new(), &BTreeMap::new(), p.canvas.sample_rate, &SpokenWord { text: "word".into(), start: 0.25, end: 0.75 });
        assert_eq!(word.src, Some((0.25, 0.5)));
        assert_eq!(current_words(&p, &[word]), [SpokenWord { text: "word".into(), start: 0.25, end: 0.5 }]);
    }

    #[test]
    fn captions_and_subtitle_cues_cover_the_end_of_overlapping_words() {
        let dir = TempDir::new().unwrap();
        let mut p = speech_project(vec![
            speech("slow", 0.0, 1.0, 0.0, 1.0),
            speech("fast", 0.25, 0.75, 0.0, 2.0),
        ]);
        p.media.insert("v".into(), Media { name: "speech".into(), path: "speech.wav".into(),
            kind: MediaKind::Audio { duration: secs_to_time(1.0) } });
        p.save(&dir.0).unwrap();
        let transcript = [heard("one", (0.0, 1.0))];
        std::fs::write(dir.0.join("transcript.json"), serde_json::to_vec(&transcript).unwrap()).unwrap();
        let hits = run(Cmd::Search { project: dir.0.clone(), phrase: "one".into() }).unwrap();
        assert_eq!(hits["hits"][0], json!({ "text": "one", "start": 0.0, "end": 1.0 }));
        let words = current_words(&p, &transcript);
        assert_eq!(set_captions(&mut p, &words, 6, "classic").unwrap(), 1);
        let caption = &p.tracks[0].items[0];
        assert_eq!(caption.end, secs_to_time(1.0));
        let cues = export_text::cues(&words, 6).unwrap();
        assert_eq!(export_text::render("srt", &cues).unwrap(), "1\n00:00:00,000 --> 00:00:01,000\none one\n\n");
        assert_eq!(export_text::render("vtt", &cues).unwrap(), "WEBVTT\n\n00:00:00.000 --> 00:00:01.000\none one\n\n");
    }

    #[test]
    fn phrase_search_finds_each_overlapping_occurrence_without_mixing_them() {
        let dir = TempDir::new().unwrap();
        let mut p = speech_project(vec![
            speech("first", 0.0, 1.0, 0.0, 1.0),
            speech("overlap", 0.125, 1.125, 0.0, 1.0),
        ]);
        p.media.insert("v".into(), Media { name: "speech".into(), path: "speech.wav".into(),
            kind: MediaKind::Audio { duration: secs_to_time(1.0) } });
        p.save(&dir.0).unwrap();
        let transcript = [heard("one", (0.25, 0.5)), heard("two", (0.5, 0.625))];
        std::fs::write(dir.0.join("transcript.json"), serde_json::to_vec(&transcript).unwrap()).unwrap();
        let hits = run(Cmd::Search { project: dir.0.clone(), phrase: "one two".into() }).unwrap();
        assert_eq!(hits["hits"], json!([
            { "text": "one two", "start": 0.25, "end": 0.625 },
            { "text": "one two", "start": 0.375, "end": 0.75 }
        ]));

        p.tracks[0].items[1].end = secs_to_time(0.625);
        p.save(&dir.0).unwrap();
        let hits = run(Cmd::Search { project: dir.0.clone(), phrase: "one two".into() }).unwrap();
        assert_eq!(hits["hits"], json!([{ "text": "one two", "start": 0.25, "end": 0.625 }]));

        let mut other = speech("distinct", 0.375, 0.5, 0.0, 1.0);
        let Content::Audio { media, .. } = &mut other.content else { unreachable!() };
        *media = "other".into();
        p.media.insert("other".into(), Media { name: "other".into(), path: "other.wav".into(),
            kind: MediaKind::Audio { duration: secs_to_time(1.0) } });
        p.tracks[0].items[1] = other;
        p.save(&dir.0).unwrap();
        let mut transcript = transcript.to_vec();
        transcript.push(Heard { media: Some("other".into()), ..heard("new", (0.0, 0.125)) });
        std::fs::write(dir.0.join("transcript.json"), serde_json::to_vec(&transcript).unwrap()).unwrap();
        let search = |phrase: &str| run(Cmd::Search { project: dir.0.clone(), phrase: phrase.into() }).unwrap();
        assert_eq!(search("one two")["hits"], json!([]));
        assert_eq!(search("one new two")["hits"], json!([{ "text": "one new two", "start": 0.25, "end": 0.625 }]));
    }

    #[test]
    fn jumpcut_retakes_keep_reused_audio_and_detect_another_recorded_take() {
        let dir = TempDir::new().unwrap();
        let mut p = audio_project(&dir.0, "tone.wav", "sine=frequency=440:sample_rate=48000:duration=2");
        let mut repeat = p.tracks[0].items[0].clone();
        p.tracks[0].items[0].end = secs_to_time(1.0);
        repeat.id = "reused".into();
        repeat.start = secs_to_time(1.0);
        repeat.end = secs_to_time(2.0);
        p.media.get_mut("audio").unwrap().kind = MediaKind::Audio { duration: repeat.end };
        p.tracks[0].items.push(repeat);
        let transcript = [
            Heard { media: Some("audio".into()), ..heard("one", (0.125, 0.25)) },
            Heard { media: Some("audio".into()), ..heard("two", (0.25, 0.375)) },
            Heard { media: Some("audio".into()), ..heard("three.", (0.375, 0.5)) },
        ];
        std::fs::write(dir.0.join("transcript.json"), serde_json::to_vec(&transcript).unwrap()).unwrap();
        let dry_run = || run(Cmd::Jumpcut(jumpcut::Options { project: dir.0.clone(), silence_db: -70.0, min_silence: 0.1,
            pad: 0.0, retakes: true, fillers: false, words: None, snap_joins: false, allow_heal: false, dry_run: true })).unwrap();
        p.save(&dir.0).unwrap();
        assert_eq!(dry_run()["cuts"], json!([]));

        let Content::Audio { src_in, .. } = &mut p.tracks[0].items[1].content else { unreachable!() };
        *src_in = secs_to_time(1.0);
        let mut other_take = transcript.to_vec();
        other_take.extend(transcript.into_iter().map(|mut w| {
            w.src = w.src.map(|(a, b)| (a + 1.0, b + 1.0));
            w
        }));
        p.save(&dir.0).unwrap();
        std::fs::write(dir.0.join("transcript.json"), serde_json::to_vec(&other_take).unwrap()).unwrap();
        let result = dry_run();
        assert_eq!(result["cuts"], json!([]));
        assert_eq!(result["kept"][0]["kind"], "retake");
        assert_eq!(result["kept"][0]["reason"], "no clean gap within 250 ms of either boundary");
    }

    #[test]
    fn transcript_projects_each_audible_occurrence_at_its_own_rate_and_trim() {
        let mut hidden = speech("hidden", 20.0, 21.0, 0.0, 1.0);
        hidden.hidden = true;
        let mut muted = speech("muted", 30.0, 31.0, 0.0, 1.0);
        let Content::Audio { gain, .. } = &mut muted.content else { unreachable!() };
        gain.volume = 0;
        let mut reverse = speech("reverse", 40.0, 41.0, 0.0, 1.0);
        let Content::Audio { speed, .. } = &mut reverse.content else { unreachable!() };
        speed.reverse = true;
        let mut p = speech_project(vec![
            speech("first", 0.0, 1.0, 0.0, 1.0),
            speech("repeat", 10.0, 10.25, 0.0, 2.0),
            hidden,
            muted,
            reverse,
        ]);
        let heard = [heard("one", (0.0, 0.25)), heard("two", (0.25, 0.75))];
        let times = |p: &Project| current_words(p, &heard).into_iter()
            .map(|w| (w.text, w.start, w.end)).collect::<Vec<_>>();
        assert_eq!(times(&p), [("one".into(), 0.0, 0.25), ("two".into(), 0.25, 0.75),
            ("one".into(), 10.0, 10.125), ("two".into(), 10.125, 10.25)]);
        p.tracks[0].items[1].hidden = true;
        assert_eq!(times(&p), [("one".into(), 0.0, 0.25), ("two".into(), 0.25, 0.75)]);
    }

    #[test]
    fn transcription_decodes_overlapping_source_samples_only_once() {
        use plastic_media::whisper::SpokenWord;
        let dir = TempDir::new().unwrap();
        let mut p = audio_project(&dir.0, "tone.wav", "sine=frequency=440:sample_rate=48000:duration=1");
        let mut repeat = p.tracks[0].items[0].clone();
        repeat.id = "repeat".into();
        repeat.start = secs_to_time(1.0);
        repeat.end = secs_to_time(1.25);
        let Content::Audio { src_in, speed, .. } = &mut repeat.content else { unreachable!() };
        *src_in = secs_to_time(0.25);
        speed.rate = 2.0;
        p.tracks[0].items.push(repeat);

        let (heard, language) = transcription::transcribe_project(&p, &dir.0, "en", |wav, language| {
            let duration = plastic_media::probe::probe(wav)?.duration;
            assert_eq!(duration, 1.0, "Whisper must only hear the source once");
            Ok((vec![SpokenWord { text: "word".into(), start: 0.5, end: 0.625 }], language.into()))
        }).unwrap();
        assert_eq!(language, "en");
        assert_eq!(heard[0].src, Some((0.5, 0.625)));
        assert_eq!(current_words(&p, &heard), [
            SpokenWord { text: "word".into(), start: 0.5, end: 0.625 },
            SpokenWord { text: "word".into(), start: 1.125, end: 1.1875 },
        ]);
    }

    #[test]
    fn transcription_decodes_one_file_shared_by_audio_and_video_items_once() {
        use plastic_media::whisper::SpokenWord;
        let dir = TempDir::new().unwrap();
        let mut p = audio_project(&dir.0, "tone.wav", "sine=frequency=440:sample_rate=48000:duration=1");
        let first = &p.tracks[0].items[0];
        let source = first.content.media().unwrap().to_owned();
        let mut video = p.media[&source].clone();
        video.path = dir.0.join(video.path);
        video.kind = MediaKind::Video { width: 320, height: 180, duration: first.end, has_audio: true };
        p.media.insert("video-alias".into(), video);
        let mut repeated = first.clone();
        repeated.id = "repeat-video".into();
        repeated.start = secs_to_time(1.0);
        repeated.end = secs_to_time(2.0);
        repeated.content = Content::Video { audio_source: None, media: "video-alias".into(), src_in: Time::ZERO,
            audio: Some(Gain::UNITY), look: Look::default(), speed: Default::default() };
        p.tracks[0].items.push(repeated);

        let (heard, _) = transcription::transcribe_project(&p, &dir.0, "en", |wav, language| {
            assert_eq!(plastic_media::probe::probe(wav)?.duration, 1.0);
            Ok((vec![SpokenWord { text: "word".into(), start: 0.25, end: 0.5 }], language.into()))
        }).unwrap();
        assert_eq!(heard.len(), 1);
        assert_eq!(current_words(&p, &heard), [
            SpokenWord { text: "word".into(), start: 0.25, end: 0.5 },
            SpokenWord { text: "word".into(), start: 1.25, end: 1.5 },
        ]);
    }

    #[test]
    fn transcript_keeps_the_audible_tail_when_one_occurrence_is_head_trimmed() {
        let p = speech_project(vec![
            speech("full", 0.0, 1.0, 0.0, 1.0),
            speech("head-trimmed", 10.125, 11.0, 0.125, 1.0),
        ]);
        let words = current_words(&p, &[heard("word", (0.0, 0.25))]);
        assert_eq!(words.iter().map(|w| (w.start, w.end)).collect::<Vec<_>>(),
            [(0.0, 0.25), (10.125, 10.25)]);
    }

    #[test]
    fn download_does_not_overwrite_existing_media() {
        use std::io::{Read, Write};
        let dir = project_dir();
        std::fs::write(dir.join("clip.wav"), b"original").unwrap();
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/clip.wav", server.local_addr().unwrap());
        let task = std::thread::spawn(move || {
            let (mut conn, _) = server.accept().unwrap();
            let mut request = [0; 2048];
            let _ = conn.read(&mut request).unwrap();
            conn.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\nConnection: close\r\n\r\nnew").unwrap();
        });
        let downloaded = agent_cli::download(&url, &dir, &Default::default()).unwrap();
        task.join().unwrap();
        let old = std::fs::read(dir.join("clip.wav")).unwrap();
        let new = std::fs::read(&downloaded).unwrap();
        std::fs::remove_dir_all(dir).unwrap();
        assert_eq!(old, b"original", "download replaced existing project media");
        assert_eq!(new, b"new");
    }

    #[test]
    fn generated_sound_does_not_overwrite_untracked_media_at_its_candidate_name() {
        let dir = project_dir();
        empty_project().save(&dir).unwrap();
        std::fs::create_dir_all(dir.join("media")).unwrap();
        let existing = dir.join("media/sfx-hit-1.wav");
        std::fs::write(&existing, b"keep this file").unwrap();

        place_sound(&dir, "sfx-hit", &[0.0, 0.0, 0.5, 0.5], 0.0, 100, "SFX", "hit").unwrap();

        assert_eq!(std::fs::read(&existing).unwrap(), b"keep this file");
        let saved = Project::load(&dir).unwrap();
        let media = saved.media.values().next().unwrap();
        assert_ne!(media.path, PathBuf::from("media/sfx-hit-1.wav"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn staged_matte_publication_refuses_unverified_editor_without_creating_destination() {
        let dir = project_dir();
        empty_project().save(&dir).unwrap();
        let mut staged = StagedMattes::new().unwrap();
        let source = staged.dir.0.join("matte.mkv");
        std::fs::write(&source, b"staged matte").unwrap();
        staged.outputs.push(source);
        let editor_lock = std::fs::OpenOptions::new().read(true).write(true)
            .open(dir.join(".plastic/editor.lock")).unwrap();
        editor_lock.lock().unwrap();

        let error = match staged.publish(&dir) {
            Ok(_) => panic!("unexpectedly published matte through an unverified editor lease"),
            Err(error) => error,
        };

        assert!(format!("{error:#}").contains("older, different, or unverified"), "{error:#}");
        assert!(!dir.join("mattes").exists(), "refusal created the project matte directory");
        drop(editor_lock);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn generated_stem_name_cannot_write_outside_the_project_media_directory() {
        let root = TempDir::new().unwrap();
        let project = root.0.join("draft.plastic");
        std::fs::create_dir_all(project.join("media")).unwrap();
        let rendered = root.0.join("rendered.wav");
        std::fs::write(&rendered, b"rendered audio").unwrap();
        let result = publish_stem(&empty_project(), &project, &rendered, "../../outside");
        assert!(result.unwrap_err().to_string().contains("media ID cannot be used as a stem filename"));
        assert_eq!(std::fs::read(rendered).unwrap(), b"rendered audio");
        assert!(!root.0.join("outside.wav").exists());
    }

    #[test]
    fn package_copies_relative_outside_media_and_keeps_inside_files() {
        let root = project_dir();
        let (dir, out) = (root.join("source"), root.join("portable"));
        std::fs::create_dir_all(dir.join("media")).unwrap();
        std::fs::write(root.join("external.wav"), b"external").unwrap();
        std::fs::write(dir.join("media/same.wav"), b"internal").unwrap();
        let mut p = empty_project();
        for (id, path) in [("same", root.join("external.wav")), ("internal", PathBuf::from("media/same.wav")), ("relative", PathBuf::from("../external.wav"))] {
            p.media.insert(id.into(), Media { name: id.into(), path, kind: MediaKind::Audio { duration: secs_to_time(1.0) } });
        }
        p.save(&dir).unwrap();
        package_cmd(&dir, &out).unwrap();
        std::fs::remove_file(root.join("external.wav")).unwrap();
        let packed = Project::load(&out).unwrap();
        let internal = std::fs::read(packed.media_path(&out, "internal").unwrap()).unwrap();
        let external = std::fs::read(packed.media_path(&out, "relative").unwrap());
        std::fs::remove_dir_all(root).unwrap();
        assert_eq!(internal, b"internal", "copied outside media overwrote media inside the project");
        assert_eq!(external.ok().as_deref(), Some(&b"external"[..]), "the package still points outside itself");
    }

    #[test]
    fn audio_clean_replace_keeps_a_muted_video_track_silent() {
        let dir = project_dir();
        let mut p = audio_project(&dir, "tone.wav", "sine=frequency=1000:sample_rate=48000:duration=1");
        p.media.get_mut("audio").unwrap().kind = MediaKind::Video { width: 2, height: 2, duration: secs_to_time(1.0), has_audio: true };
        p.tracks[0].kind = TrackKind::Video;
        p.tracks[0].muted = true;
        p.tracks[0].items[0].content = Content::Video { audio_source: None, media: "audio".into(), src_in: Time::ZERO, audio: Some(Gain::UNITY), look: Default::default(), speed: Default::default() };
        p.save(&dir).unwrap();
        assert!(plastic_core::plan::audio_segments(&p).is_empty());
        run(Cmd::Audio { cmd: AudioCmd::Clean { project: dir.clone(), media: "audio".into(), hum: false, replace: true } }).unwrap();
        let after = Project::load(&dir).unwrap();
        std::fs::remove_dir_all(dir).unwrap();
        assert!(plastic_core::plan::audio_segments(&after).is_empty(), "clean --replace made a muted track audible");
    }

    #[test]
    fn audio_clean_refuses_unverified_editor_without_publishing_media() {
        let dir = project_dir();
        audio_project(&dir, "tone.wav", "sine=frequency=1000:sample_rate=48000:duration=1").save(&dir).unwrap();
        let editor_lock = std::fs::OpenOptions::new().read(true).write(true)
            .open(dir.join(".plastic/editor.lock")).unwrap();
        editor_lock.lock().unwrap();

        let result = run(Cmd::Audio { cmd: AudioCmd::Clean {
            project: dir.clone(), media: "audio".into(), hum: false, replace: true,
        }});

        let error = result.unwrap_err();
        assert!(format!("{error:#}").contains("older, different, or unverified"), "{error:#}");
        assert!(!dir.join("media/audio-clean.wav").exists(), "refusal published a cleaned WAV");
        assert!(!dir.join("media").exists(), "refusal created project media directory");
        assert!(!Project::load(&dir).unwrap().media.contains_key("audio-clean"));
        drop(editor_lock);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn audio_clean_keeps_wav_when_postcommit_history_cleanup_fails() {
        let dir = project_dir();
        let project = audio_project(&dir, "tone.wav", "sine=frequency=1000:sample_rate=48000:duration=1");
        project.save(&dir).unwrap();
        let revs = dir.join(".revs");
        std::fs::create_dir_all(&revs).unwrap();
        let old = std::fs::read(dir.join("project.json")).unwrap();
        std::fs::write(revs.join("1.json"), old).unwrap();
        std::fs::write(revs.join("1.meta.json"), b"broken").unwrap();

        let result = run(Cmd::Audio { cmd: AudioCmd::Clean {
            project: dir.clone(), media: "audio".into(), hum: false, replace: true,
        }});

        let error = result.unwrap_err();
        assert!(plastic_core::history::is_post_commit_error(&error), "{error:#}");
        let manifest: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.join("project.json")).unwrap()).unwrap();
        let path = manifest["project"]["media"]["audio-clean"]["path"].as_str().expect("committed clean media");
        let asset = dir.join(path);
        assert!(asset.is_file(), "post-commit error deleted referenced asset {path}");

        std::fs::remove_file(dir.join(".revs/1.meta.json")).unwrap();
        let mut removed = Project::load(&dir).unwrap();
        for item in removed.tracks.iter_mut().flat_map(|track| &mut track.items) {
            if let Content::Audio { media, .. } = &mut item.content && media == "audio-clean" {
                *media = "audio".into();
            }
        }
        removed.media.remove("audio-clean");
        plastic_core::history::save_with_history(&removed, &dir, "remove cleaned media").unwrap();
        assert!(!Project::load(&dir).unwrap().media.contains_key("audio-clean"));

        let restored = plastic_core::history::undo(&dir, None).unwrap();
        assert!(restored.media.contains_key("audio-clean"));
        assert!(asset.is_file(), "undo restored an asset reference whose file was deleted");
        std::fs::remove_dir_all(dir).unwrap();
    }


    #[test]
    fn audio_separate_places_aligned_stems_and_silences_the_source() {
        if !plastic_media::separate::is_ready() {
            eprintln!("skipped: separation not set up");
            return;
        }
        let dir = project_dir();
        let mut p = audio_project(&dir, "tone.wav", "sine=frequency=440:sample_rate=48000:duration=1");
        p.tracks[0].items[0].start = secs_to_time(2.0);
        p.tracks[0].items[0].end = secs_to_time(2.5);
        p.save(&dir).unwrap();
        let transcript = json!([
            {"text":"874","start":2.05,"end":2.1,"media":"audio","src":[0.05,0.1]},
            {"text":"874","start":2.2,"end":2.25,"media":"audio","src":[0.2,0.25]},
            {"text":"874","start":2.4,"end":2.45,"media":"audio","src":[0.4,0.45]}
        ]);
        std::fs::write(dir.join("transcript.json"), serde_json::to_vec(&transcript).unwrap()).unwrap();
        let search = || run(Cmd::Search { project: dir.clone(), phrase: "874".into() }).unwrap();
        let srt = || {
            let file = dir.join("speech.srt");
            let report = run(Cmd::Transcript { cmd: TranscriptCmd::Export { project: dir.clone(), format: "srt".into(), out: file.clone(), words: 1 } }).unwrap();
            assert_eq!(report["cues"], 3);
            std::fs::read_to_string(file).unwrap()
        };
        let before = search();
        assert_eq!(before["hits"].as_array().unwrap().len(), 3);
        let expected = "1\n00:00:02,050 --> 00:00:02,100\n874\n\n2\n00:00:02,200 --> 00:00:02,250\n874\n\n3\n00:00:02,400 --> 00:00:02,450\n874\n\n";
        assert_eq!(srt(), expected);
        let out = run(Cmd::Audio { cmd: AudioCmd::Separate { project: Some(dir.clone()), media: Some("tone.wav".into()), mode: "dialogue".into(), place: true, setup: false } }).unwrap();
        let after = Project::load(&dir).unwrap();
        assert_eq!(out["clips_placed"], 1, "{out}");
        assert!(after.media.contains_key("audio-dialogue") && after.media.contains_key("audio-music"));
        let item = |id: &str| after.tracks.iter().flat_map(|t| &t.items).find(|i| i.id == id).unwrap().clone();
        for stem in ["audio-dialogue", "audio-music"] {
            let i = item(stem);
            assert_eq!((i.start, i.end), (secs_to_time(2.0), secs_to_time(2.5)));
        }
        assert!(matches!(&item("audio").content, Content::Audio { gain, .. } if gain.volume == 0));
        assert_eq!(search(), before);
        assert_eq!(srt(), expected);
        let mut edited = after.clone();
        edited.tracks[0].items.clear();
        edited.tracks.iter_mut().find(|t| t.id == "dialogue").unwrap().items[0].start = secs_to_time(2.125);
        edited.save(&dir).unwrap();
        assert_eq!(search()["hits"][0]["start"], 2.175, "the word follows the stem after the original clip is deleted");
        edited.tracks.iter_mut().find(|t| t.id == "dialogue").unwrap().muted = true;
        edited.save(&dir).unwrap();
        assert_eq!(search()["hits"], json!([]), "the music alone cannot stand in for dialogue");
        assert!(!dir.join("media").read_dir().unwrap().any(|e| e.unwrap().file_name().to_string_lossy().starts_with(".separate")));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn already_placed_dialogue_restores_source_anchored_words() {
        let mut p = empty_project();
        let source = Item { id: "clip".into(), name: "camera".into(), start: Time::ZERO, end: secs_to_time(1.0),
            content: Content::Video { audio_source: None, media: "camera".into(), src_in: Time::ZERO, audio: None, look: Look::default(), speed: Default::default() },
            hidden: false, z_index: 0.0, unsupported: Default::default() };
        p.tracks.push(Track { unsupported: Default::default(), id: "video".into(), name: "Video".into(), kind: TrackKind::Video,
            visible: true, muted: false, solo: false, locked: false, items: vec![source.clone()] });
        p.media.insert("camera".into(), Media { name: "camera.mp4".into(), path: "camera.mp4".into(), kind: MediaKind::Video { width: 2, height: 2, duration: secs_to_time(1.0), has_audio: true } });
        for (label, name, id) in [("dialogue", "Dialogue", "camera-dialogue-2"), ("music", "Music", "camera-music")] {
            let stem = separated_stem_item(&source, id, label, Time::ZERO, Gain::UNITY, Default::default(), secs_to_time(1.0)).unwrap();
            let track = separated_stem_track(&mut p, name, [true, false, false, false]).unwrap();
            p.media.insert(id.into(), Media { name: format!("{id}.wav"), path: PathBuf::from(format!("media/{id}.wav")), kind: MediaKind::Audio { duration: secs_to_time(1.0) } });
            plastic_core::ops::apply(&mut p, &plastic_core::ops::Op::Insert { track, item: Box::new(stem) }).unwrap();
        }
        let mut heard = parse_transcript(br#"[{"text":"874","start":0.1,"end":0.2,"media":"camera","src":[0.1,0.2]}]"#).unwrap();
        let words = current_words(&p, &heard);
        assert_eq!(words.iter().map(|w| (w.text.as_str(), w.start, w.end)).collect::<Vec<_>>(), [("874", 0.1, 0.2)]);
        let stems = plastic_core::transcript::legacy_stem_sources(&p);
        let newly_heard = anchor_word(&audible(&p), &stems, &stems, p.canvas.sample_rate, &words[0]);
        assert_eq!(newly_heard.aligned, ["camera-dialogue-2"]);
        assert!(align_transcript(&mut heard, "camera", "camera-dialogue-2"));

        let dialogue = p.tracks.iter_mut().find(|t| t.id == "dialogue").unwrap();
        let stem = &mut dialogue.items[0];
        stem.id = "clip-dialogue~2".into();
        stem.start = secs_to_time(1.0);
        stem.end = secs_to_time(1.075);
        let Content::Audio { src_in, .. } = &mut stem.content else { unreachable!() };
        *src_in = secs_to_time(0.05);
        let words = current_words(&p, &heard);
        assert_eq!(words.iter().map(|w| (w.text.as_str(), w.start, w.end)).collect::<Vec<_>>(), [("874", 1.05, 1.075)]);

        let Content::Video { audio, .. } = &mut p.tracks[0].items[0].content else { unreachable!() };
        *audio = Some(Gain::UNITY);
        assert_eq!(current_words(&p, &heard).iter().map(|w| w.start).collect::<Vec<_>>(), [0.1, 1.05],
            "audible original and stem on different parts of the timeline both count");
        p.tracks.iter_mut().find(|t| t.id == "dialogue").unwrap().items.clear();
        let original = &mut p.tracks[0].items[0];
        (original.start, original.end) = (secs_to_time(2.0), secs_to_time(3.0));
        let words = current_words(&p, &[newly_heard]);
        assert_eq!(words.iter().map(|w| (w.text.as_str(), w.start, w.end)).collect::<Vec<_>>(), [("874", 2.1, 2.2)]);
    }

    #[test]
    fn legacy_dialogue_links_survive_deleting_the_original_clip() {
        for (offset, historical, expected) in [(0, false, 1), (0, true, 1), (100, false, 0)] {
            let dir = TempDir::new().unwrap();
            let mut p = speech_project(vec![speech("original", 0.0, 1.0, 0.0, 1.0)]);
            let Content::Audio { gain, .. } = &mut p.tracks[0].items[0].content else { unreachable!() };
            gain.volume = 0;
            let id = "v-dialogue";
            let track = separated_stem_track(&mut p, "Dialogue", [true, false, false, false]).unwrap();
            for (id, path) in [("v", "original.wav"), (id, "media/v-dialogue.wav")] {
                p.media.insert(id.into(), Media { name: path.rsplit('/').next().unwrap().into(), path: path.into(),
                    kind: MediaKind::Audio { duration: secs_to_time(1.0) } });
            }
            let stem = separated_stem_item(&p.tracks[0].items[0], id, "dialogue", Time::from_millis(offset),
                Gain::UNITY, Default::default(), secs_to_time(1.0)).unwrap();
            plastic_core::ops::apply(&mut p, &plastic_core::ops::Op::Insert { track, item: Box::new(stem) }).unwrap();
            p.save(&dir.0).unwrap();
            let transcript = serde_json::to_vec(&[heard("one", (0.2, 0.3))]).unwrap();
            std::fs::write(dir.0.join("transcript.json"), &transcript).unwrap();
            let (_, rev) = Project::load_revision(&dir.0).unwrap();
            p.tracks[0].items.clear();
            if historical {
                plastic_core::history::save_with_history(&p, &dir.0, "old delete").unwrap();
            } else {
                save_timeline(&p, &dir.0, "delete original", &rev).unwrap();
            }
            let hits = run(Cmd::Search { project: dir.0.clone(), phrase: "one".into() }).unwrap();
            assert_eq!(hits["hits"].as_array().unwrap().len(), expected);
            if expected == 1 {
                assert_eq!(hits["hits"][0]["start"], 0.2);
                if historical {
                    let (_, rev) = Project::load_revision(&dir.0).unwrap();
                    p.name = "new edit after legacy delete".into();
                    save_timeline(&p, &dir.0, "edit after legacy delete", &rev).unwrap();
                }
                assert_eq!(read_transcript(&dir.0).unwrap()[0].aligned, [id]);
            }
        }
    }

    #[test]
    fn hidden_or_misplaced_cutouts_do_not_cover_a_behind_subject_title() {
        use plastic_core::model::{MatteRef, TextStyle};
        let track = |id: &str, item| Track { unsupported: Default::default(), id: id.into(), name: id.into(), kind: TrackKind::Video,
            visible: true, muted: false, items: vec![item], locked: false, solo: false };
        let video = Item {
            id: "video".into(), name: "video".into(), start: Time::ZERO, end: secs_to_time(3.0),
            content: Content::Video { audio_source: None, media: "camera".into(), src_in: Time::ZERO, audio: None,
                look: Look::default(), speed: Default::default() },
            hidden: false, z_index: 0.0, unsupported: Default::default(),
        };
        let mut title = video.clone();
        title.id = "title".into();
        title.unsupported.insert("captionComposition".into(), json!({"mode":"behind-subject"}));
        title.content = Content::Text { text: "title".into(), style: TextStyle::default(), look: Look::default() };
        let mut cutout = video.clone();
        cutout.id = "cutout".into();
        cutout.end = secs_to_time(2.0);
        if let Content::Video { look, .. } = &mut cutout.content {
            look.matte = Some(MatteRef { media: "matte".into(), first: Time::ZERO, invert: false });
        }
        let mut p = empty_project();
        p.tracks = vec![track("cutout", cutout), track("title", title), track("video", video)];
        let spans = |p: &Project| unprepared_behind_subject(p).into_iter().flat_map(|id| {
            let (ti, ii) = plastic_core::ops::find(p, id).unwrap();
            uncovered_cutouts(p, ti, &p.tracks[ti].items[ii]).into_iter().map(|(_, a, b)| (a, b))
        }).collect::<Vec<_>>();
        assert_eq!(spans(&p), [(secs_to_time(2.0), secs_to_time(3.0))]);
        p.tracks[0].visible = false;
        assert_eq!(spans(&p), [(Time::ZERO, secs_to_time(3.0))]);
        p.tracks[0].visible = true;
        p.tracks.swap(0, 1);
        assert_eq!(spans(&p), [(Time::ZERO, secs_to_time(3.0))]);
        p.tracks.swap(0, 1);
        if let Content::Video { media, .. } = &mut p.tracks[0].items[0].content {
            *media = "other-camera".into();
        }
        assert_eq!(spans(&p), [(Time::ZERO, secs_to_time(3.0))]);
        p.tracks[1].visible = false;
        assert!(spans(&p).is_empty());
    }

    #[test]
    fn prepare_persists_only_aligned_generated_cutouts_in_one_undo_step() {
        use plastic_core::model::MatteRef;
        use plastic_core::plan::plan_at;
        let dir = TempDir::new().unwrap();
        let mut p = empty_project();
        let end = secs_to_time(1.0);
        let camera = Item { id: "camera".into(), name: "Camera".into(), start: Time::ZERO, end,
            content: Content::Video { audio_source: None, media: "video".into(), src_in: Time::ZERO, audio: None,
                look: Look::default(), speed: Default::default() },
            hidden: false, z_index: 0.0, unsupported: Default::default() };
        let mut title = camera.clone();
        title.id = "title".into();
        title.content = Content::Text { text: "Title".into(), style: Default::default(), look: Look::default() };
        title.unsupported.insert("captionComposition".into(), json!({"mode":"behind-subject"}));
        let cutout = |id: &str, media: &str, x| {
            let mut item = camera.clone();
            item.id = id.into();
            item.name = "Camera (cutout)".into();
            let Content::Video { look, .. } = &mut item.content else { unreachable!() };
            look.matte = Some(MatteRef { media: media.into(), first: Time::ZERO, invert: false });
            look.transform.x = x;
            item
        };
        let track = |id: &str, name: &str, item| Track { unsupported: Default::default(), id: id.into(), name: name.into(), kind: TrackKind::Video,
            visible: true, muted: false, items: vec![item], locked: false, solo: false };
        p.tracks = vec![
            track("cutout", "Cutout", cutout("generated", "matte-camera-1", 0.0)),
            track("cutout-2", "Cutout", cutout("handmade", "manual", 0.0)),
            track("cutout-3", "Cutout", cutout("misaligned", "matte-camera-2", 10.0)),
            track("title", "Title", title),
            track("video", "Video", camera),
        ];
        for (id, path) in [("video", "camera.mp4"), ("manual", "manual.mkv"),
            ("matte-camera-1", "mattes/matte-camera-1.mkv"), ("matte-camera-2", "mattes/matte-camera-2.mkv")]
        {
            p.media.insert(id.into(), Media { name: path.rsplit('/').next().unwrap().into(), path: path.into(),
                kind: MediaKind::Video { width: 640, height: 360, duration: end, has_audio: false } });
        }
        p.save(&dir.0).unwrap();
        prepare_mattes(&dir.0, &|_| Ok(())).unwrap();
        let mut saved = Project::load(&dir.0).unwrap();
        let (binding, _) = saved.tracks[0].items[0].bound_matte().expect("generated matte migrated");
        assert_eq!((binding.clip.as_str(), binding.from, binding.to), ("camera", Time::ZERO, end));
        assert_eq!(saved.tracks[1..3], p.tracks[1..3], "standalone and misaligned cutouts are unchanged");
        prepare_mattes(&dir.0, &|_| Ok(())).unwrap();
        assert_eq!(plastic_core::history::list(&dir.0).unwrap().len(), 1);
        plastic_core::ops::apply(&mut saved, &plastic_core::ops::Op::Patch { item: "camera".into(),
            set: json!({"look":{"transform":{"x":200},"crop":{"left":17}}}) }).unwrap();
        let layers = plan_at(&saved, secs_to_time(0.5));
        let layer = layers.iter().find(|l| l.matte.is_some_and(|m| m.media == "matte-camera-1")).unwrap();
        assert_eq!((layer.look.unwrap().transform.x, layer.look.unwrap().crop.left), (200.0, 17.0));
        assert_eq!(plastic_core::history::undo(&dir.0, None).unwrap(), p);
    }

    #[test]
    fn matte_coverage_and_frame_time_follow_the_bound_clip_after_retiming() {
        use plastic_core::model::{MatteBinding, MatteRef, Speed, TextStyle};
        use plastic_core::plan::{Source, plan_at};
        let t = secs_to_time;
        let mut p = empty_project();
        let mut clip = Item { id: "camera".into(), name: "camera".into(), start: t(1.0), end: t(2.5),
            content: Content::Video { audio_source: None, media: "camera".into(), src_in: t(1.0), audio: None, look: Look::default(), speed: Speed { rate: 2.0, ..Speed::default() } },
            hidden: false, z_index: 0.0, unsupported: Default::default() };
        let mut cutout = clip.clone();
        cutout.id = "cutout".into();
        (cutout.start, cutout.end) = (Time::ZERO, t(1.0));
        if let Content::Video { look, .. } = &mut cutout.content {
            look.matte = Some(MatteRef { media: "matte".into(), first: t(1.0), invert: false });
            look.matte_binding = Some(MatteBinding { clip: clip.id.clone(), from: t(1.0), to: t(3.0) });
        }
        let mut title = clip.clone();
        title.id = "title".into();
        (title.start, title.end) = (Time::ZERO, t(3.0));
        title.unsupported.insert("captionComposition".into(), json!({"mode":"behind-subject"}));
        title.content = Content::Text { text: "title".into(), style: TextStyle::default(), look: Look::default() };
        let track = |id: &str, item| Track { unsupported: Default::default(), id: id.into(), name: id.into(), kind: TrackKind::Video,
            visible: true, muted: false, items: vec![item], locked: false, solo: false };
        p.tracks = vec![track("cutout", cutout), track("title", title), track("video", clip.clone())];
        let uncovered = |p: &Project| uncovered_cutouts(p, 1, &p.tracks[1].items[0]).into_iter()
            .map(|(id, a, b)| (id.to_owned(), a, b)).collect::<Vec<_>>();
        let masked_time = |p: &Project, at| plan_at(p, at).into_iter().find_map(|l| match (l.matte, l.source) {
            (Some(m), Source::Video { at, .. }) if m.media == "matte" => Some(at),
            _ => None,
        });
        assert_eq!(uncovered(&p), [("camera".into(), t(3.0), t(4.0))]);
        assert_eq!(masked_time(&p, t(1.5)), Some(t(2.0)));
        assert_eq!(masked_time(&p, t(2.0)), None, "the next source second has no prepared matte");

        let Content::Video { speed, .. } = &mut clip.content else { unreachable!() };
        speed.reverse = true;
        p.tracks[2].items[0] = clip.clone();
        assert_eq!(uncovered(&p), [("camera".into(), t(3.0), t(4.0))]);
        assert_eq!(masked_time(&p, t(1.25)), None);
        assert_eq!(masked_time(&p, t(1.75)), Some(t(2.5) - Time(706)));

        clip.id = "same-file-other-clip".into();
        p.tracks[2].items[0] = clip;
        assert_eq!(uncovered(&p), [("same-file-other-clip".into(), t(1.0), t(4.0))]);
        assert_eq!(masked_time(&p, t(1.75)), None);
    }

    #[test]
    fn audio_beats_marks_the_beats_a_trimmed_clip_plays() {
        let dir = project_dir();
        // 120 BPM: a decaying 60 Hz hit every half second.
        let mut p = audio_project(&dir, "beat.wav", "aevalsrc=0.8*sin(2*PI*60*t)*exp(-20*mod(t\\,0.5)):s=48000:d=8");
        let item = &mut p.tracks[0].items[0];
        let Content::Audio { src_in, .. } = &mut item.content else { unreachable!() };
        *src_in = Time::from_millis(1000);
        (item.start, item.end) = (Time::from_millis(3000), Time::from_millis(5000));
        p.markers.push(plastic_core::model::Marker { id: "mine".into(), at: Time::ZERO, name: "Intro".into() });
        p.save(&dir).unwrap();
        let beats = |every, markers| run(Cmd::Audio { cmd: AudioCmd::Beats { project: dir.clone(), media: "audio".into(), from: None, to: None, every, markers, pulse: None, amount: 0.1 } }).unwrap();
        let found = beats(1, false);
        assert!((found["bpm"].as_f64().unwrap() - 120.0).abs() < 1.0, "{found}");
        assert_eq!(Project::load(&dir).unwrap().markers.len(), 1);
        for every in [1, 2] {
            beats(every, true);
            let p = Project::load(&dir).unwrap();
            assert_eq!(p.markers[0].id, "mine");
            let times: Vec<f64> = p.markers[1..].iter().map(|m| m.at.secs()).collect();
            assert!((4 / every as usize).abs_diff(times.len()) <= 1, "{times:?}");
            assert!(times.iter().all(|t| (3.0..5.0).contains(t) && ((t * 2.0).round() / 2.0 - t).abs() < 0.03), "{times:?}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_pulse_kicks_a_title_on_each_beat_and_refuses_existing_scale_keys() {
        use plastic_core::{model::Look, motion::animate};
        let dir = project_dir();
        let mut p = audio_project(&dir, "beat.wav", "aevalsrc=0.8*sin(2*PI*60*t)*exp(-20*mod(t\\,0.5)):s=48000:d=8");
        p.tracks[0].items[0].end = Time::from_millis(8000);
        let mut title = p.tracks[0].items[0].clone();
        title.id = "title".into();
        (title.start, title.end) = (Time::from_millis(1000), Time::from_millis(3000));
        title.content = Content::Text { text: "GO".into(), style: Default::default(), look: Look { transform: plastic_core::model::Transform { scale: 2.0, ..Default::default() }, ..Default::default() } };
        let mut track = p.tracks[0].clone();
        (track.id, track.kind, track.items) = ("titles".into(), TrackKind::Video, vec![title]);
        p.tracks.insert(0, track);
        p.save(&dir).unwrap();
        let pulse = |item: &str| run(Cmd::Audio { cmd: AudioCmd::Beats { project: dir.clone(), media: "audio".into(), from: None, to: None, every: 1, markers: false, pulse: Some(item.into()), amount: 0.25 } });
        assert!(pulse("nobody").unwrap_err().to_string().contains("no item"));
        let hits: Vec<f64> = serde_json::from_value(pulse("title").unwrap()["pulses"].clone()).unwrap();
        assert!((3..=5).contains(&hits.len()), "{hits:?}");
        let p = Project::load(&dir).unwrap();
        let Content::Text { look, .. } = &p.tracks[0].items[0].content else { unreachable!() };
        for at in &hits {
            let scale = |after: f64| animate(look, Time::try_from_secs(at - 1.0 + after).unwrap()).scale;
            assert!((scale(0.0) - 2.5).abs() < 0.01 && (scale(0.36) - 2.0).abs() < 0.01, "{at}: {} {}", scale(0.0), scale(0.36));
        }
        assert!(pulse("title").unwrap_err().to_string().contains("already has scale keyframes"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn audio_source_takes_a_media_name_like_silence_does() {
        let dir = project_dir();
        let p = audio_project(&dir, "tone.wav", "sine=frequency=1000:sample_rate=48000:duration=1");
        let name = p.media.values().next().unwrap().name.clone();
        let (_, by_name) = audio_source(&p, &dir, Some(&name)).unwrap();
        let (_, by_id) = audio_source(&p, &dir, Some(p.media.keys().next().unwrap())).unwrap();
        assert_eq!(by_name, by_id);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn audio_clean_resolves_names_and_paths_before_replacing_source_audio() {
        let tmp = TempDir::new().unwrap();
        let p = audio_project(&tmp.0, "tone.wav", "sine=frequency=1000:sample_rate=48000:duration=1");
        let tone = p.media_path(&tmp.0, "audio").unwrap();
        for input in ["tone.wav", tone.to_str().unwrap(), "audio"] {
            p.save(&tmp.0).unwrap();
            let result = run(Cmd::Audio { cmd: AudioCmd::Clean { project: tmp.0.clone(), media: input.into(), hum: false, replace: true } }).unwrap();
            assert_eq!(result, json!({"media": "audio-clean", "items_switched": 1}));
            let after = Project::load(&tmp.0).unwrap();
            assert_eq!(after.tracks[0].items[0].content.media(), Some("audio-clean"));
        }
        let other = TempDir::new().unwrap();
        p.save(&tmp.0).unwrap();
        let standalone = other.0.join("stand alone.wav");
        std::fs::copy(tone, &standalone).unwrap();
        let result = run(Cmd::Audio { cmd: AudioCmd::Clean { project: tmp.0.clone(), media: standalone.to_str().unwrap().into(), hum: false, replace: true } }).unwrap();
        assert_eq!(result, json!({"media": "stand-alone-clean", "items_switched": 0}));
    }

    #[test]
    fn placed_stems_keep_reverse_trim_and_track_state() {
        use plastic_core::model::{Item, Speed, TrackKind};
        let speed = Speed { rate: 2.0, reverse: true, source_end: Some(secs_to_time(8.0)), ..Default::default() };
        let clip = Item { id: "reverse".into(), name: "reverse".into(), start: secs_to_time(2.0), end: secs_to_time(7.0), content: Content::Audio { media: "source".into(), src_in: secs_to_time(3.0), gain: Gain::UNITY, speed }, hidden: true, z_index: 0.0, unsupported: BTreeMap::new() };
        let placed = separated_stem_item(&clip, "dialogue", "dialogue", secs_to_time(3.0), Gain::UNITY, speed, secs_to_time(10.0)).unwrap();
        // Reverse playback covers source_end - src_in (5 s of source at 2x = 2.5 s), not stem_len - src_in.
        assert_eq!((placed.start, placed.end), (clip.start, secs_to_time(4.5)));
        assert!(placed.hidden, "hidden source clips stay hidden");
        assert!(matches!(placed.content, Content::Audio { ref media, src_in, speed: s, .. } if media == "dialogue" && src_in == secs_to_time(3.0) && s == speed));

        let mut p = empty_project();
        p.tracks.push(Track { unsupported: Default::default(), id: "source-track".into(), name: "Source".into(), kind: TrackKind::Audio, visible: false, muted: true, locked: true, solo: true, items: vec![clip] });
        let id = separated_stem_track(&mut p, "Dialogue", [false, true, true, true]).unwrap();
        let track = p.tracks.iter().find(|t| t.id == id).unwrap();
        assert_eq!([track.visible, track.muted, track.locked, track.solo], [false, true, true, true]);
        assert_eq!(separated_stem_track(&mut p, "Dialogue", [false, true, true, true]).unwrap(), id, "the same state reuses the track");
    }

    #[test]
    fn relinking_audio_drops_words_anchored_to_the_old_file() {
        let dir = project_dir();
        audio_project(&dir, "tone.wav", "sine=frequency=1000:sample_rate=48000:duration=1").save(&dir).unwrap();
        audio_project(&dir, "replacement.wav", "anullsrc=r=48000:cl=mono:d=1");
        std::fs::write(dir.join("transcript.json"), br#"[{"text":"hello","start":0.1,"end":0.2,"media":"audio","src":[0.1,0.2]}]"#).unwrap();
        run(Cmd::Media { cmd: MediaCmd::Relink { project: dir.clone(), id: Some("audio".into()), file: Some(dir.join("replacement.wav")), folder: None } }).unwrap();
        let found = run(Cmd::Search { project: dir.clone(), phrase: "hello".into() });
        std::fs::remove_dir_all(dir).unwrap();
        assert!(found.is_err(), "replacement audio kept words heard in the old file: {found:?}");
    }

    #[test]
    fn cutout_goes_below_a_caption_track_that_is_not_first() {
        let mut p = empty_project();
        p.tracks = [TrackKind::Video, TrackKind::Caption, TrackKind::Video].into_iter().enumerate()
            .map(|(n, kind)| Track { unsupported: Default::default(), id: n.to_string(), name: n.to_string(), kind, visible: true, muted: false, items: vec![], locked: false, solo: false })
            .collect();
        assert_eq!(cutout_track_index(&p, 2), 2);
        assert_eq!(cutout_track_index(&p, 0), 0);
    }

    fn empty_project() -> Project {
        Project {
            id: "test".into(),
            name: "test".into(),
            canvas: Canvas { width: 2, height: 2, fps: 60, sample_rate: 48_000 },
            media: BTreeMap::new(),
            tracks: Vec::new(),
            provenance: None, markers: Default::default(), }
    }

    fn audio_project(dir: &Path, name: &str, source: &str) -> Project {
        let audio = dir.join(name);
        let output = std::process::Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-f", "lavfi", "-i"])
            .arg(source)
            .arg("-y")
            .arg(&audio)
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));

        let mut project = empty_project();
        project.media.insert("audio".into(), Media {
            name: name.into(),
            path: PathBuf::from(name),
            kind: MediaKind::Audio { duration: Time::from_millis(1_000) },
        });
        project.tracks.push(Track {
            unsupported: Default::default(),
            id: "audio".into(),
            name: "Audio".into(),
            kind: TrackKind::Audio,
            visible: true,
            muted: false,
            items: vec![Item {
                id: "audio".into(),
                name: "Audio".into(),
                start: Time::ZERO,
                end: Time::from_millis(1_000),
                content: Content::Audio { media: "audio".into(), src_in: Time::ZERO, gain: Gain::UNITY, speed: Default::default(), },
                unsupported: BTreeMap::new(), hidden: Default::default(), z_index: Default::default(), }], locked: Default::default(), solo: Default::default(), });
        project
    }

    #[test]
    fn normalize_reports_an_actual_noop_without_creating_history() {
        let dir = project_dir();
        audio_project(&dir, "tone.wav", "sine=frequency=1000:sample_rate=48000:duration=1").save(&dir).unwrap();
        let before = run(Cmd::Audio { cmd: AudioCmd::Loudness {
            project: dir.clone(), media_arg: None, media: None, from: None, to: None,
        } }).unwrap();
        let project_bytes = std::fs::read(dir.join("project.json")).unwrap();
        let history = plastic_core::history::list(&dir).unwrap();

        let result = run(Cmd::Audio { cmd: AudioCmd::Normalize {
            project: dir.clone(), target: before["integrated_lufs"].as_f64().unwrap(), ceiling: 0.0,
        } }).unwrap();

        assert_eq!(result["changed"], false, "{result}");
        assert_eq!(result["reason"], "already_at_target", "{result}");
        assert_eq!(result["gain_db"], 0.0, "{result}");
        assert_eq!(result["before"], before, "{result}");
        assert_eq!(result["after"], before, "{result}");
        assert_eq!(std::fs::read(dir.join("project.json")).unwrap(), project_bytes);
        assert_eq!(plastic_core::history::list(&dir).unwrap(), history);

        let target = before["integrated_lufs"].as_f64().unwrap() + 1.0;
        let ceiling = before["true_peak_dbtp"].as_f64().unwrap();
        let peak_blocked = run(Cmd::Audio { cmd: AudioCmd::Normalize {
            project: dir.clone(), target, ceiling,
        } }).unwrap();
        assert_eq!(peak_blocked["changed"], false, "{peak_blocked}");
        assert_eq!(peak_blocked["reason"], "at_true_peak_ceiling", "{peak_blocked}");
        let message = peak_blocked["message"].as_str().unwrap();
        assert!(message.contains("below the") && message.contains("LUFS target"), "{message}");
        assert!(message.contains("--target-lufs") && message.contains("--limiter-ceiling-dbtp"), "{message}");
        assert_eq!(peak_blocked["before"], before, "{peak_blocked}");
        assert_eq!(peak_blocked["after"], before, "{peak_blocked}");
        assert_eq!(std::fs::read(dir.join("project.json")).unwrap(), project_bytes);
        assert_eq!(plastic_core::history::list(&dir).unwrap(), history);

        let mut maxed = Project::load(&dir).unwrap();
        for item in maxed.tracks.iter_mut().flat_map(|track| &mut track.items) {
            if let Content::Audio { gain, .. } = &mut item.content {
                gain.volume = 200;
            }
        }
        maxed.save(&dir).unwrap();
        let before_maxed = run(Cmd::Audio { cmd: AudioCmd::Loudness {
            project: dir.clone(), media_arg: None, media: None, from: None, to: None,
        } }).unwrap();
        let bytes_at_max = std::fs::read(dir.join("project.json")).unwrap();
        let history_at_max = plastic_core::history::list(&dir).unwrap();
        let saturated = run(Cmd::Audio { cmd: AudioCmd::Normalize {
            project: dir.clone(), target: before_maxed["integrated_lufs"].as_f64().unwrap() + 1.0,
            ceiling: 0.0,
        } }).unwrap();
        assert_eq!(saturated["changed"], false, "{saturated}");
        assert_eq!(saturated["reason"], "all_items_at_max_volume", "{saturated}");
        assert!(saturated["message"].as_str().unwrap().contains("maximum volume"), "{saturated}");
        assert_eq!(saturated["before"], before_maxed, "{saturated}");
        assert_eq!(saturated["after"], before_maxed, "{saturated}");
        assert_eq!(std::fs::read(dir.join("project.json")).unwrap(), bytes_at_max);
        assert_eq!(plastic_core::history::list(&dir).unwrap(), history_at_max);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn normalize_reports_silence_without_creating_history() {
        let dir = project_dir();
        audio_project(&dir, "silence.wav", "anullsrc=r=48000:cl=stereo:d=1").save(&dir).unwrap();
        let project_bytes = std::fs::read(dir.join("project.json")).unwrap();
        let history = plastic_core::history::list(&dir).unwrap();
        let result = run(Cmd::Audio { cmd: AudioCmd::Normalize {
            project: dir.clone(), target: -14.0, ceiling: -1.0,
        } }).unwrap();
        assert_eq!(result["changed"], false, "{result}");
        assert_eq!(result["reason"], "silent_mix", "{result}");
        assert!(result["message"].as_str().unwrap().contains("silent"), "{result}");
        assert_eq!(std::fs::read(dir.join("project.json")).unwrap(), project_bytes);
        assert_eq!(plastic_core::history::list(&dir).unwrap(), history);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn edits_invalidate_search_times_but_dry_runs_do_not() {
        let dir = project_dir();
        let p = audio_project(&dir, "tone.wav", "sine=frequency=1000:sample_rate=48000:duration=1");
        p.save(&dir).unwrap();
        let transcript = br#"[{"text":"hello","start":0.1,"end":0.2}]"#;
        std::fs::write(dir.join("transcript.json"), transcript).unwrap();
        let ops = dir.join("ops.json");
        std::fs::write(&ops, br#"[{"op":"move","item":"audio","start":"1s"}]"#).unwrap();
        run(Cmd::Edit { project: dir.clone(), ops: ops.clone(), dry_run: true, expect_rev: None }).unwrap();
        assert_eq!(run(Cmd::Search { project: dir.clone(), phrase: "hello".into() }).unwrap()["hits"][0]["start"], 0.1);
        run(Cmd::Edit { project: dir.clone(), ops, dry_run: false, expect_rev: None }).unwrap();
        assert!(run(Cmd::Search { project: dir.clone(), phrase: "hello".into() }).is_err(), "edit returned obsolete speech times");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn undo_invalidates_search_times_only_on_success() {
        let dir = project_dir();
        let mut p = audio_project(&dir, "tone.wav", "sine=frequency=1000:sample_rate=48000:duration=1");
        p.save(&dir).unwrap();
        p.tracks[0].items[0].start = Time::from_millis(1000);
        p.tracks[0].items[0].end = Time::from_millis(2000);
        plastic_core::history::save_with_history(&p, &dir, "move").unwrap();
        let transcript = br#"[{"text":"hello","start":1.1,"end":1.2}]"#;
        std::fs::write(dir.join("transcript.json"), transcript).unwrap();
        assert!(run(Cmd::Undo { project: dir.clone(), rev: Some(999) }).is_err());
        assert_eq!(std::fs::read(dir.join("transcript.json")).unwrap(), transcript);
        run(Cmd::Undo { project: dir.clone(), rev: None }).unwrap();
        assert!(run(Cmd::Search { project: dir.clone(), phrase: "hello".into() }).is_err(), "undo reused a transcript for different audio");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn placed_media_add_invalidates_search_but_failed_and_library_add_do_not() {
        let dir = project_dir();
        audio_project(&dir, "tone.wav", "sine=frequency=1000:sample_rate=48000:duration=1").save(&dir).unwrap();
        let transcript = br#"[{"text":"hello","start":0.1,"end":0.2}]"#;
        std::fs::write(dir.join("transcript.json"), transcript).unwrap();
        let before = std::fs::read(dir.join("project.json")).unwrap();
        let add = |id: &str, track: Option<&str>| Cmd::Media { cmd: MediaCmd::Add {
            project: dir.clone(), file: dir.join("tone.wav"), id: Some(id.into()),
            track: track.map(str::to_owned), at: 1.0, still: 5.0, files: vec![], no_copy: false, copy: false, download: Default::default(),
        }};
        assert!(run(add("invalid", Some("missing"))).is_err());
        assert_eq!(std::fs::read(dir.join("project.json")).unwrap(), before);
        assert_eq!(std::fs::read(dir.join("transcript.json")).unwrap(), transcript);
        run(add("library", None)).unwrap();
        assert_eq!(run(Cmd::Search { project: dir.clone(), phrase: "hello".into() }).unwrap()["hits"][0]["start"], 0.1);
        run(add("placed", Some("audio"))).unwrap();
        assert_eq!(Project::load(&dir).unwrap().item_count(), 2);
        assert!(run(Cmd::Search { project: dir.clone(), phrase: "hello".into() }).is_err(), "added audio reused an obsolete transcript");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn media_relink_invalidates_search_only_on_success() {
        let dir = project_dir();
        audio_project(&dir, "tone.wav", "sine=frequency=1000:sample_rate=48000:duration=1").save(&dir).unwrap();
        audio_project(&dir, "replacement.wav", "anullsrc=r=48000:cl=mono:d=1");
        let transcript = br#"[{"text":"hello","start":0.1,"end":0.2}]"#;
        std::fs::write(dir.join("transcript.json"), transcript).unwrap();
        let before = std::fs::read(dir.join("project.json")).unwrap();
        assert!(run(Cmd::Media { cmd: MediaCmd::Relink {
            project: dir.clone(), id: Some("missing".into()), file: Some(dir.join("replacement.wav")), folder: None,
        }}).is_err());
        assert_eq!(std::fs::read(dir.join("project.json")).unwrap(), before);
        assert_eq!(std::fs::read(dir.join("transcript.json")).unwrap(), transcript);
        run(Cmd::Media { cmd: MediaCmd::Relink {
            project: dir.clone(), id: Some("audio".into()), file: Some(dir.join("replacement.wav")), folder: None,
        }}).unwrap();
        assert!(Project::load(&dir).unwrap().media["audio"].path.ends_with("replacement.wav"));
        assert!(run(Cmd::Search { project: dir.clone(), phrase: "hello".into() }).is_err(), "replacement audio reused an obsolete transcript");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn media_remove_cannot_change_transcribed_audio() {
        let dir = project_dir();
        let mut p = audio_project(&dir, "tone.wav", "sine=frequency=1000:sample_rate=48000:duration=1");
        p.media.insert("unused".into(), p.media["audio"].clone());
        p.save(&dir).unwrap();
        let transcript = br#"[{"text":"hello","start":0.1,"end":0.2}]"#;
        std::fs::write(dir.join("transcript.json"), transcript).unwrap();
        let before = std::fs::read(dir.join("project.json")).unwrap();
        assert!(run(Cmd::Media { cmd: MediaCmd::Rm { project: dir.clone(), id: "audio".into(), ids: vec![] }}).is_err());
        assert_eq!(std::fs::read(dir.join("project.json")).unwrap(), before);
        run(Cmd::Media { cmd: MediaCmd::Rm { project: dir.clone(), id: "unused".into(), ids: vec![] }}).unwrap();
        assert_eq!(Project::load(&dir).unwrap().tracks, p.tracks);
        assert_eq!(std::fs::read(dir.join("transcript.json")).unwrap(), transcript);
        assert_eq!(run(Cmd::Search { project: dir.clone(), phrase: "hello".into() }).unwrap()["hits"][0]["start"], 0.1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn media_add_rejects_invalid_timeline_times_without_saving() {
        let dir = project_dir();
        audio_project(&dir, "tone.wav", "sine=frequency=1000:sample_rate=48000:duration=1").save(&dir).unwrap();
        let before = std::fs::read(dir.join("project.json")).unwrap();
        for at in [f64::NAN, f64::INFINITY, 1e20] {
            let result = run(Cmd::Media { cmd: MediaCmd::Add {
                project: dir.clone(), file: dir.join("tone.wav"), id: Some("added".into()),
                track: Some("audio".into()), at, still: 5.0, files: vec![], no_copy: false, copy: false, download: Default::default(),
            }});
            assert!(result.is_err(), "invalid placement time {at} was accepted");
            assert_eq!(std::fs::read(dir.join("project.json")).unwrap(), before);
            assert!(!dir.join(".revs").exists());
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn media_relink_rejects_wrong_kind_without_saving() {
        let dir = project_dir();
        audio_project(&dir, "tone.wav", "sine=frequency=1000:sample_rate=48000:duration=1").save(&dir).unwrap();
        let file = dir.join("image.png");
        write_png(&file, 1, 1, &[255, 0, 0, 255]).unwrap();
        let before = std::fs::read(dir.join("project.json")).unwrap();
        let result = run(Cmd::Media { cmd: MediaCmd::Relink {
            project: dir.clone(), id: Some("audio".into()), file: Some(file), folder: None,
        }});
        assert!(result.is_err(), "relink accepted image for audio media");
        assert_eq!(std::fs::read(dir.join("project.json")).unwrap(), before);
        assert!(!dir.join(".revs").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn media_relink_refreshes_the_replacement_metadata() {
        let dir = project_dir();
        audio_project(&dir, "tone.wav", "sine=frequency=1000:sample_rate=48000:duration=1").save(&dir).unwrap();
        let file = dir.join("replacement.wav");
        let status = std::process::Command::new("ffmpeg")
            .args(["-nostdin", "-v", "error", "-f", "lavfi", "-i", "anullsrc=r=48000:cl=mono:d=2"])
            .arg(&file).status().unwrap();
        assert!(status.success());
        run(Cmd::Media { cmd: MediaCmd::Relink {
            project: dir.clone(), id: Some("audio".into()), file: Some(file), folder: None,
        }}).unwrap();
        let p = Project::load(&dir).unwrap();
        assert_eq!(p.media["audio"].kind, MediaKind::Audio { duration: Time::from_millis(2_000) });
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn audio_levels_from_only_measures_the_remaining_file() {
        let dir = project_dir();
        audio_project(&dir, "tone.wav", "sine=frequency=1000:sample_rate=48000:duration=1").save(&dir).unwrap();
        let result = run(Cmd::Audio { cmd: AudioCmd::Levels {
            project: dir.clone(), media_arg: None, media: Some("audio".into()), points: 1,
            from: Some(0.5), to: None,
        }}).unwrap();
        let level = result["dbfs"][0].as_f64().unwrap();
        assert!((-22.0..-20.0).contains(&level), "{level}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn jumpcut_without_audio_fails_without_changing_the_project() {
        let dir = project_dir();
        let mut project = empty_project();
        project.media.insert("video".into(), Media {
            name: "silent.mov".into(),
            path: PathBuf::from("silent.mov"),
            kind: MediaKind::Video { width: 2, height: 2, duration: Time::from_millis(1_000), has_audio: false },
        });
        project.tracks.push(Track {
            unsupported: Default::default(),
            id: "video".into(),
            name: "Video".into(),
            kind: TrackKind::Video,
            visible: true,
            muted: false,
            items: vec![Item {
                id: "clip".into(),
                name: "clip".into(),
                start: Time::ZERO,
                end: Time::from_millis(1_000),
                content: Content::Video { audio_source: None, media: "video".into(), src_in: Time::ZERO, audio: None, look: Look::default(), speed: Default::default(), },
                unsupported: BTreeMap::new(), hidden: Default::default(), z_index: Default::default(), }], locked: Default::default(), solo: Default::default(), });
        project.save(&dir).unwrap();
        let before = std::fs::read(dir.join("project.json")).unwrap();

        let result = run(Cmd::Jumpcut(jumpcut::Options {
            project: dir.clone(),
            silence_db: -38.0,
            min_silence: 0.35,
            pad: 0.1,
            retakes: false,
            fillers: false,
            words: None,
            snap_joins: false,
            allow_heal: false,
            dry_run: false,
        }));

        assert!(result.unwrap_err().to_string().contains("no audible audio"));
        assert_eq!(std::fs::read(dir.join("project.json")).unwrap(), before);
        assert!(!dir.join(".plastic-tmp").exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn jumpcut_rejects_invalid_numeric_options_before_mixing_or_writing() {
        let dir = project_dir();
        audio_project(&dir, "silence.wav", "anullsrc=r=48000:cl=mono:d=1").save(&dir).unwrap();
        let before = std::fs::read(dir.join("project.json")).unwrap();
        for (silence_db, min_silence, pad, detail) in [
            (-38.0, 0.35, -0.1, "padding"),
            (-38.0, 0.35, f64::INFINITY, "padding"),
            (f32::NAN, 0.35, 0.1, "threshold"),
            (-38.0, 0.0, 0.1, "minimum silence"),
        ] {
            let result = run(Cmd::Jumpcut(jumpcut::Options {
                project: dir.clone(),
                silence_db,
                min_silence,
                pad,
                retakes: false,
                fillers: false,
                words: None,
                snap_joins: false,
                allow_heal: false,
                dry_run: false,
            }));
            assert!(result.unwrap_err().to_string().contains(detail));
            assert_eq!(std::fs::read(dir.join("project.json")).unwrap(), before);
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn transcribe_error_does_not_leave_mix_files_in_the_project() {
        let dir = project_dir();
        let mut project = empty_project();
        project.media.insert("audio".into(), Media {
            name: "missing.wav".into(),
            path: PathBuf::from("missing.wav"),
            kind: MediaKind::Audio { duration: Time::from_millis(1_000) },
        });
        project.tracks.push(Track {
            unsupported: Default::default(),
            id: "audio".into(),
            name: "Audio".into(),
            kind: TrackKind::Audio,
            visible: true,
            muted: false,
            items: vec![Item {
                id: "audio".into(),
                name: "Audio".into(),
                start: Time::ZERO,
                end: Time::from_millis(1_000),
                content: Content::Audio { media: "audio".into(), src_in: Time::ZERO, gain: Gain::UNITY, speed: Default::default(), },
                unsupported: BTreeMap::new(), hidden: Default::default(), z_index: Default::default(), }], locked: Default::default(), solo: Default::default(), });
        project.save(&dir).unwrap();

        let result = run(Cmd::Transcribe { project: dir.clone(), captions: false, language: "en".into(), words: 6, preset: "classic".into() });

        let error = format!("{:#}", result.unwrap_err());
        assert!(!dir.join(".plastic-tmp").exists());
        // Transcription now names a missing source before it tries to mix (since #199).
        assert!(error.contains("Source media is missing") && error.contains("missing.wav"), "{error}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn transcribe_without_audio_fails_before_writing() {
        let dir = project_dir();
        empty_project().save(&dir).unwrap();
        let before = std::fs::read(dir.join("project.json")).unwrap();

        let result = run(Cmd::Transcribe { project: dir.clone(), captions: false, language: "en".into(), words: 6, preset: "classic".into() });

        assert!(result.unwrap_err().to_string().contains("no audible audio"));
        assert_eq!(std::fs::read(dir.join("project.json")).unwrap(), before);
        assert!(!dir.join("transcript.json").exists());
        assert!(!dir.join(".plastic-tmp").exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn jumpcut_dry_run_preserves_existing_project_files() {
        let dir = project_dir();
        let project = audio_project(&dir, "tone.wav", "sine=frequency=440:sample_rate=48000:duration=1");
        project.save(&dir).unwrap();
        std::fs::create_dir_all(dir.join(".plastic-tmp")).unwrap();
        std::fs::write(dir.join(".plastic-tmp/sentinel"), "keep").unwrap();
        std::fs::write(dir.join("transcript.json"), "[]").unwrap();
        let before = std::fs::read(dir.join("project.json")).unwrap();

        let result = run(Cmd::Jumpcut(jumpcut::Options {
            project: dir.clone(),
            silence_db: -38.0,
            min_silence: 0.35,
            pad: 0.1,
            retakes: true,
            fillers: false,
            words: None,
            snap_joins: false,
            allow_heal: false,
            dry_run: true,
        }));

        let result = result.unwrap();
        assert_eq!(result["applied"], false);
        assert_eq!(result["cuts"], json!([]));
        assert_eq!(result["removed_seconds"], 0.0);
        assert_eq!(result["duration"], 1.0);
        assert_eq!(std::fs::read(dir.join("project.json")).unwrap(), before);
        assert_eq!(std::fs::read(dir.join(".plastic-tmp/sentinel")).unwrap(), b"keep");
        assert_eq!(std::fs::read(dir.join("transcript.json")).unwrap(), b"[]");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn anchored_transcript_survives_timeline_saves() {
        let dir = project_dir();
        empty_project().save(&dir).unwrap();
        let words = r#"[{"text":"hi","start":1.0,"end":1.5,"media":"v","src":[1.0,1.5]}]"#;
        std::fs::write(dir.join("transcript.json"), words).unwrap();
        save_timeline(&empty_project(), &dir, "edit", &revision_of(&dir).unwrap()).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("transcript.json")).unwrap(), words);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn no_op_timeline_save_returns_the_exact_existing_revision() {
        let dir = project_dir();
        let project = empty_project();
        std::fs::create_dir_all(&dir).unwrap();
        let bytes = serde_json::to_vec(&plastic_core::model::ProjectFile::new(project)).unwrap();
        std::fs::write(dir.join("project.json"), &bytes).unwrap();
        let expected = plastic_core::merge::revision(&bytes);

        let actual = save_timeline(&empty_project(), &dir, "edit", &expected).unwrap();

        assert_eq!(actual, expected, "a no-op must report the bytes actually on disk");
        assert_eq!(std::fs::read(dir.join("project.json")).unwrap(), bytes);
        assert!(!dir.join(".revs").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_word_heard_without_length_gets_part_of_the_word_beside_it() {
        let words = |times: &[(i64, i64)], len| with_length(times.iter().map(|&(start, end)| plastic_core::model::Word {
            text: "w".into(), start: Time::from_millis(start), end: Time::from_millis(end) }).collect(), Time::from_millis(len))
            .iter().map(|w| (w.start, w.end)).collect::<Vec<_>>();
        let ms = |times: &[(i64, i64)]| times.iter().map(|&(a, b)| (Time::from_millis(a), Time::from_millis(b))).collect::<Vec<_>>();
        assert_eq!(words(&[(0, 400), (400, 400), (400, 800)], 800), ms(&[(0, 200), (200, 400), (400, 800)]));
        assert_eq!(words(&[(0, 0), (0, 400)], 400), ms(&[(0, 200), (200, 400)]));
        assert_eq!(words(&[(0, 100), (300, 300), (500, 600)], 600), ms(&[(0, 100), (300, 500), (500, 600)]));
        assert_eq!(words(&[(0, 0)], 1), ms(&[(0, 1)]));
    }

    #[test]
    fn generated_caption_ids_skip_ids_used_by_other_tracks() {
        use plastic_core::model::{Item, Track, TrackKind};
        let mut p = empty_project();
        p.tracks = vec![Track {
            unsupported: Default::default(),
            id: "video".into(), name: "Video".into(), kind: TrackKind::Video,
            visible: true, muted: false, items: vec![Item {
                id: "cap0".into(), name: "existing".into(), start: Time::ZERO,
                end: Time::from_millis(1000), content: plastic_core::model::Content::Text {
                    text: "other track".into(), style: Default::default(), look: Default::default(),
                }, hidden: false, z_index: 0.0, unsupported: Default::default(),
            }], locked: false, solo: false,
        }];
        let words = [
            plastic_media::whisper::SpokenWord { text: "one".into(), start: 0.0, end: 0.2 },
            plastic_media::whisper::SpokenWord { text: "two".into(), start: 1.0, end: 1.2 },
        ];

        assert_eq!(set_captions(&mut p, &words, 1, "classic").unwrap(), 2);

        let captions = p.tracks.iter().find(|track| track.kind == TrackKind::Caption).unwrap();
        assert_eq!(captions.items.iter().map(|item| item.id.as_str()).collect::<Vec<_>>(), ["cap1", "cap2"]);
        assert!(p.problems().is_empty(), "{}", p.problems().join("\n"));
    }

    #[test]
    fn jumpcut_aborts_before_saving_when_transcript_cannot_be_invalidated() {
        let dir = project_dir();
        let project = audio_project(&dir, "silence.wav", "anullsrc=r=48000:cl=mono:d=1");
        project.save(&dir).unwrap();
        std::fs::create_dir(dir.join("transcript.json")).unwrap();
        let before = std::fs::read(dir.join("project.json")).unwrap();

        let result = run(Cmd::Jumpcut(jumpcut::Options {
            project: dir.clone(),
            silence_db: -38.0,
            min_silence: 0.35,
            pad: 0.1,
            retakes: false,
            fillers: false,
            words: None,
            snap_joins: false,
            allow_heal: false,
            dry_run: false,
        }));

        assert!(format!("{:#}", result.unwrap_err()).contains("stale transcript"));
        assert_eq!(std::fs::read(dir.join("project.json")).unwrap(), before);
        assert!(dir.join("transcript.json").is_dir());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn jumpcut_save_failure_restores_the_transcript() {
        let dir = project_dir();
        std::fs::write(dir.join("transcript.json"), "[]").unwrap();
        // A directory where project.json belongs makes the final rename fail.
        std::fs::create_dir(dir.join("project.json")).unwrap();

        let error = format!("{:#}", save_timeline(&empty_project(), &dir, "jumpcut", "any").unwrap_err());

        assert!(error.contains("save jumpcut project"), "{error}");
        assert!(dir.join("project.json").is_dir());
        assert_eq!(std::fs::read(dir.join("transcript.json")).unwrap(), b"[]");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn jumpcut_saves_the_cut_and_invalidates_transcript() {
        let dir = project_dir();
        audio_project(&dir, "silence.wav", "anullsrc=r=48000:cl=mono:d=1").save(&dir).unwrap();
        std::fs::write(dir.join("transcript.json"), "[]").unwrap();

        let result = run(Cmd::Jumpcut(jumpcut::Options {
            project: dir.clone(),
            silence_db: -38.0,
            min_silence: 0.35,
            pad: 0.1,
            retakes: true,
            fillers: false,
            words: None,
            snap_joins: false,
            allow_heal: false,
            dry_run: false,
        })).unwrap();

        assert_eq!(result["applied"], true);
        assert_eq!(result["removed_seconds"], 0.8);
        assert_eq!(result["duration"], 0.2);
        assert_eq!(Project::load(&dir).unwrap().duration(), Time::from_millis(200));
        assert!(!dir.join("transcript.json").exists());
        assert!(!dir.join("project.json.tmp").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn jumpcut_finds_pauses_under_music_and_keeps_the_music_whole() {
        let dir = project_dir();
        let mut p = audio_project(&dir, "talk.wav", "aevalsrc='0.3*sin(2*PI*220*t)*(lt(t\\,0.2)+gt(t\\,0.8))':s=48000:d=1");
        let song = audio_project(&dir, "song.wav", "sine=frequency=440:sample_rate=48000:duration=1");
        let (id, media) = song.media.into_iter().next().unwrap();
        p.media.insert("song".into(), media);
        let mut track = song.tracks.into_iter().next().unwrap();
        (track.id, track.name) = ("music".into(), "Music".into());
        let item = &mut track.items[0];
        item.id = "song".into();
        let plastic_core::model::Content::Audio { media, .. } = &mut item.content else { panic!("{id} is not a sound") };
        *media = "song".into();
        p.tracks.push(track);
        p.markers.push(plastic_core::model::Marker { id: "end".into(), at: Time::from_millis(900), name: "End".into() });
        p.save(&dir).unwrap();

        let result = run(Cmd::Jumpcut(jumpcut::Options { project: dir.clone(), silence_db: -38.0, min_silence: 0.35, pad: 0.1,
            retakes: false, fillers: false, words: None, snap_joins: false, allow_heal: false, dry_run: false })).unwrap();
        let removed = result["removed_seconds"].as_f64().unwrap();
        assert!((0.35..0.45).contains(&removed), "{result}");
        let after = Project::load(&dir).unwrap();
        let music = &after.tracks.iter().find(|track| track.id == "music").unwrap().items;
        assert_eq!(music.len(), 1, "the music must not jump at the cut");
        assert_eq!((music[0].start, music[0].end), (Time::ZERO, after.duration()));
        assert!((after.markers[0].at.secs() - (0.9 - removed)).abs() < 0.001);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_save_that_loses_the_revision_check_publishes_no_transcript() {
        let dir = project_dir();
        let mut p = empty_project();
        p.save(&dir).unwrap();
        let rev = revision_of(&dir).unwrap();
        // Someone else saves after this command read the project (what `transcribe --captions` does while whisper runs).
        let mut newer = p.clone();
        newer.name = "concurrent edit".into();
        newer.save(&dir).unwrap();
        p.name = "mine".into();
        assert!(save_with_transcript(&p, &dir, "transcribe --captions", &rev, b"[]").is_err());
        let leftovers = std::fs::read_dir(&dir).unwrap().flatten().any(|e| e.file_name().to_string_lossy().ends_with(".tmp"));
        let name = Project::load(&dir).unwrap().name;
        let published = dir.join("transcript.json").exists();
        std::fs::remove_dir_all(dir).unwrap();
        assert_eq!(name, "concurrent edit");
        assert!(!published, "the losing command published its transcript");
        assert!(!leftovers);
    }

    #[test]
    fn a_winning_guarded_save_publishes_the_transcript_with_the_timeline() {
        let dir = project_dir();
        let mut p = empty_project();
        p.save(&dir).unwrap();
        let rev = revision_of(&dir).unwrap();
        p.name = "renamed".into();
        save_with_transcript(&p, &dir, "test", &rev, b"[]").unwrap();
        assert_eq!(std::fs::read(dir.join("transcript.json")).unwrap(), b"[]");
        assert_eq!(Project::load(&dir).unwrap().name, "renamed");
        assert!(save_with_transcript(&p, &dir, "test", &rev, b"[1]").is_err());
        assert_eq!(std::fs::read(dir.join("transcript.json")).unwrap(), b"[]");
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[cfg(test)]
mod tests_round10;

//! MCP argument and result adapters. All editor work goes through the CLI command dispatcher.

use crate::{
    AppCmd, AudioCmd, Cmd, MediaCmd, TempDir, agent_audio, agent_cli, library, mcp, run,
    shellexpand_home,
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

#[path = "app_chat.rs"]
pub(crate) mod app_chat;

fn string(description: &str) -> Value {
    field("string", description)
}
fn number(description: &str) -> Value {
    field("number", description)
}
fn integer(description: &str) -> Value {
    field("integer", description)
}
fn boolean(description: &str) -> Value {
    field("boolean", description)
}
fn field(ty: &str, description: &str) -> Value {
    json!({ "type": ty, "description": description })
}
fn choices(values: &[&str], description: &str) -> Value {
    json!({ "type": "string", "enum": values, "description": description })
}

pub fn list() -> Vec<Value> {
    let standalone =
        |name, desc, props, required: &[&str]| mcp::tool_spec(name, desc, props, required, None);
    let project = |name, desc, props, required: &[&str]| {
        mcp::tool_spec(name, desc, props, required, Some(true))
    };
    let editor = |name, desc, props, required: &[&str]| {
        mcp::tool_spec(name, desc, props, required, Some(false))
    };
    let media = string("Project media id or file name, or a path to a source file.");
    let from =
        number("Start second. Source time for a media file; timeline time for a project mix.");
    let to = number("End second. Source time for a media file; timeline time for a project mix.");
    let out = string("Output file path.");
    vec![
        standalone(
            "list_motion_templates",
            "List built-in motion templates with JSON parameter schemas and default durations. For new graphics use the recommended -v2 IDs listed first.",
            json!({}),
            &[],
        ),
        project(
            "create_motion_graphic",
            "Place a built-in motion template as an editable code graphic without rendering. Call list_motion_templates for its parameters.",
            json!({
                "template": string("Use a -v2 template ID for new graphics. Unsuffixed IDs preserve the original rendering."),
                "params": field("object", "Parameter overrides. Omitted values use the template defaults."),
                "at": number("Start second on the timeline. Defaults to zero."),
                "duration": number("Length in seconds. Defaults to the template duration."),
                "track": string("Existing video track name or ID. Defaults to the Graphics track.")
            }),
            &["template"],
        ),
        standalone(
            "list_projects",
            "List local projects, most recently modified first, with paths, duration and item counts. Search by display name to identify the project before editing.",
            json!({
                "root": string("Library directory to scan instead of the default. The current directory is also checked."),
                "search": string("Part of the display name, case-insensitive."), "limit": integer("Maximum matches to return; default 50.")
            }),
            &[],
        ),
        standalone(
            "create_project",
            "Create an empty project (1920x1080 at 30 fps unless width, height, fps are set) with video and caption tracks. Add media with add_media, then place items with apply_timeline.",
            json!({
                "name": string("Display name. Becomes the folder name in the library unless out is set."),
                "out": string("Optional .plastic project folder."), "open": boolean("Open the new window after creating the project."),
                "focus": boolean("Open the project and bring its window to the front."),
                "width": integer("Canvas width in pixels. Default 1920."), "height": integer("Canvas height in pixels. Default 1080."),
                "fps": integer("Frames per second. Default 30.")
            }),
            &["name"],
        ),
        project(
            "verify_timeline",
            "Lint the saved timeline and find picture flashes and mid-speech audio cuts. Use a time range after a local edit. Full retake verification can be slow. Results contain ripple proposals, not raw trim ops. fixJoins applies repairs in the requested range in one undo step. A repair can ripple items after the range.",
            json!({
                "fixJoins": boolean("Repair audio joins and picture flashes in the saved timeline. Default false."),
                "allowHeal": boolean("Permit restoration of previously deleted material. Requires fixJoins. Default false."),
                "from_time": { "type": "number", "minimum": 0, "description": "Check from this timeline second, inclusive." },
                "to_time": { "type": "number", "minimum": 0, "description": "Check before this timeline second, exclusive." },
                "no_retakes": boolean("Skip Whisper retakes and fragment confirmation. Still check cached words and acoustic joins. Default false."),
                "script_diff": boolean("Compare the audible edit with the captions in two Whisper passes. Propose cuts only. Default false."),
                "export_fps": integer("Delivery frame rate to check for gaps. Defaults to 60 fps.")
            }),
            &[],
        ),
        project(
            "remove_words",
            "Remove fillers or repeated takes with ripple edits and one undo step. Transcribe the project first. Cuts snap to quiet gaps near the transcript boundaries. Review kept words and run verify_timeline before export.",
            json!({
                "words": string("Comma-separated words or phrases instead of the default filler list."),
                "fillers": boolean("Remove fillers. Default true."),
                "retakes": boolean("Remove repeated takes. Default false."),
                "dryRun": boolean("Report cuts and kept words without editing. Default false.")
            }),
            &[],
        ),
        project(
            "timeline_history",
            "List saved timeline revisions newest first, with labels and item counts. Use a numeric revision from this list with undo_timeline.",
            json!({}),
            &[],
        ),
        project(
            "undo_timeline",
            "Restore the latest saved snapshot, or specify a revision from timeline_history. This makes another revision, so you can undo the restore.",
            json!({
                "rev": integer("Optional numeric history revision; not the plastic:rev hash from source.")
            }),
            &[],
        ),
        project(
            "list_media",
            "List media ids and names, file paths, on-disk status and use counts. An id is unambiguous and can be used as src in timeline.tsx.",
            json!({}),
            &[],
        ),
        project(
            "add_media",
            "Add files or links before placing them. Local files stay where they are; links download into the project. The returned ids work in timeline.tsx. With track, files are placed at at.",
            json!({
                "paths": { "type": "array", "minItems": 1, "items": string("File path or URL.") },
                "file": string("One file or URL instead of paths."), "id": string("Optional media id for a single file."),
                "track": string("Optional track id for placement."), "at": number("Timeline second for placement, default 0."),
                "still": number("Duration in seconds for a placed still, default 5."),
                "copy": boolean("Copy local sources into the project bundle instead of referencing them."),
                "noProxy": boolean("Import without automatically building a playback proxy."),
                "proxyLater": boolean("Queue the playback proxy and return a job ID for proxy_job_status.")
            }),
            &[],
        ),
        standalone(
            "proxy_job_status",
            "Report the percent and estimated seconds remaining for a queued import proxy.",
            json!({"job_id": string("Job ID returned by add_media with proxyLater.")}),
            &["job_id"],
        ),
        project(
            "download_media",
            "Download a direct media URL, local file URL, or a link that yt-dlp supports, then register the file in the project. Use only media you have permission to use.",
            json!({
                "url": string("Link to the media."), "audioOnly": boolean("Extract M4A audio instead of video; requires yt-dlp."),
                "maxHeight": integer("Prefer a video at or below this height when yt-dlp offers one; otherwise it may fall back to an uncapped format.")
            }),
            &["url"],
        ),
        mcp::tool_spec(
            "capture_web_page",
            "Capture a web page in local headless Chromium and return the screenshot. With project, add it as still media and return its media id. Supply a selector for one element or fullPage for the entire page.",
            json!({
                "url": string("HTTP(S) page to open without saved browser cookies."), "out": out,
                "fullPage": boolean("Capture the full page."), "selector": string("CSS selector for a single element."),
                "width": integer("Viewport width in CSS pixels; default 1440."), "height": integer("Viewport height in CSS pixels; default 900."),
                "scale": number("Device scale, 1 to 4, default 2."), "theme": choices(&["light", "dark", "force-dark"], "Page color scheme."),
                "wait": number("Extra seconds to wait after navigation."),
                "fullMotion": boolean("Retain the page's normal motion preference.")
            }),
            &["url"],
            Some(false),
        ),
        project(
            "probe_media",
            "Inspect the source's duration, video size, frame rate, codec, frame index and audio settings. A path works even if you have not imported the file.",
            json!({ "media": media }),
            &["media"],
        ),
        project(
            "stabilize_media",
            "Analyze source camera motion and return its report. Cached reports are read-only; set refresh to explicitly recompute. Applying settings is opt-in and creates one undoable revision for every timeline use.",
            merged(json!({
                "media": media,
                "mode": choices(&["lock", "smooth"], "Correction mode; defaults to lock."),
                "strength": { "type": "number", "minimum": 0, "maximum": 1, "description": "Correction strength; defaults to 1." },
                "maxZoom": { "type": "number", "minimum": 1, "maximum": 4, "description": "Maximum crop zoom; defaults to 1.25." },
                "report": boolean("Read an existing cached analysis only. Never refresh or edit the project."),
                "from": { "type": "number", "minimum": 0, "description": "Report-only window start in source seconds." },
                "to": { "type": "number", "exclusiveMinimum": 0, "description": "Report-only window end in source seconds, exclusive." },
                "refresh": boolean("Explicitly recompute the analysis."),
                "applyAll": boolean("Apply the selected settings to every timeline use as one revision-guarded undo step.")
            }), crate::stabilize_cmd::mcp_props()),
            &["media"],
        ),
        project(
            "detect_scenes",
            "List source seconds when a video cuts. Lower the threshold to catch more subtle changes; inspect the resulting times with grab_frame.",
            json!({
                "media": media, "threshold": number("Scene score between 0 and 1; default 0.3.")
            }),
            &["media"],
        ),
        project(
            "detect_silence",
            "Find stretches that fall below the level threshold in source seconds. Returns detected silence and the padded cut ranges jumpcut would use.",
            json!({
                "media": media, "thresholdDb": number("dBFS threshold, default -38."), "minDuration": number("Minimum silence in seconds, default 0.35.")
            }),
            &["media"],
        ),
        project(
            "detect_beats",
            "Find the tempo and beat times of music in source seconds, each with a strength from 0 to 1. Low confidence means there is no steady beat. Set markers to put a timeline marker on every beat of the placed clips, then cut on those times.",
            json!({
                "media": media, "from": number("First source second."), "to": number("Last source second."),
                "every": integer("Keep one beat in this many, default 1. 4 is one per bar in 4/4."),
                "markers": boolean("Replace the timeline's beat markers with these beats, in one undo step."),
                "pulse": string("Item id. Gives this video, image, text or graphic a scale kick on every beat, as keyframes."),
                "amount": number("Extra size on the beat with pulse, default 0.1 (10 %).")
            }),
            &["media"],
        ),
        project(
            "grab_frame",
            "Return a PNG of one frame from a media file. Time is relative to the source, not the timeline. Large PNG replies are downscaled. Use look for composited timeline frames.",
            json!({
                "media": media, "at": number("Source second, default 0."), "width": integer("Requested width in pixels. Omit for native dimensions.")
            }),
            &["media"],
        ),
        project(
            "measure_frame",
            "Measure one source frame in pixels. Returns the frame size, the bounding box of pixels brighter than the luma threshold inside the box (or the whole frame), the box's mean colour as hex, and the hex colour at each point. Use it to find a picture's exact edges on a black canvas or to read colours.",
            json!({
                "media": media, "at": number("Source second, default 0."),
                "box": string("Only measure inside this pixel box: x,y,width,height."),
                "threshold": integer("Luma 0-255 a pixel must exceed, default 24."),
                "points": string("Pixels to read colours at: x,y;x,y.")
            }),
            &["media"],
        ),
        project(
            "filmstrip",
            "Return a contact sheet of a source video. Result text lists each tile's source second in reading order. Choose a count, an interval, or exact times.",
            json!({
                "media": media, "count": integer("Number of evenly spaced samples, default 12."),
                "every": number("Sample every N seconds, starting at zero."), "at": { "type": "array", "items": number("Source second.") },
                "columns": integer("Tiles per row."), "tileWidth": integer("Width of one tile, default 320.")
            }),
            &["media"],
        ),
        project(
            "matte_media",
            "Use Apple Vision locally to isolate a person or foreground object in video or a still. Without out, embed a still PNG or return a temporary H.264 MP4 path. Set out to save a PNG, an H.264 .mp4, or a lossless .mkv.",
            json!({
                "media": media, "from": from, "to": to, "out": out, "cutout": boolean("For a still image, return its subject on a transparent background."),
                "fast": boolean("Use a coarser mask. Reuse the previous mask for identical video frames."),
                "force": boolean("Recompute a cached result."),
                "occlusion": boolean("Return a hard mask for behind-subject compositing."),
                "subject": choices(&["person", "object"], "What to isolate: person (default) or foreground object.")
            }),
            &["media"],
        ),
        project(
            "transcribe_media",
            "Run local Whisper on the first audio stream and return words with source times. A cached transcript is reused. Set timeline to map the words through audible clips and their trims and speeds.",
            json!({
                "media": media, "format": choices(&["text", "words", "json", "srt", "vtt"], "Text representation; the result includes word timings in every format."),
                "language": string("Language code or auto, the default."), "force": boolean("Re-run recognition even if a result is cached."),
                "timeline": boolean("Use current timeline seconds instead of source seconds."),
                "from": number("First second to report in the selected clock."),
                "to": number("Stop before this second in the selected clock.")
            }),
            &["media"],
        ),
        project(
            "search_transcript",
            "Find a phrase in cached transcripts, ignoring case and punctuation. Reports source hits per media and hits in the current timeline. Does not run Whisper.",
            json!({
                "phrase": string("Words to find in order.")
            }),
            &["phrase"],
        ),
        project(
            "caption_from_transcript",
            "Build word-timed captions. Without apply, return TSX and change nothing. With apply, prepare missing person mattes for behind-subject presets before saving. Apple Vision can take a long time on long footage.",
            json!({
                "wordsPerCaption": integer("Maximum words per caption, default 6."), "preset": string("Caption preset ID, default classic-v2. Use a legacy ID only to match existing captions."),
                "language": string("Recognition language for audible sources without saved words, default auto."), "trackName": string("Optional caption track display name."),
                "apply": boolean("Save the generated captions to the timeline.")
            }),
            &[],
        ),
        project(
            "sync_audio",
            "Match the clocks of two recordings by cross-correlating their audio. Report offset, drift and confidence. With apply, move and retime mediaB's items against mediaA.",
            json!({
                "mediaA": string("Reference media ID, name, or file."),
                "mediaB": string("Media to align: ID, name, or file."),
                "apply": boolean("Save the alignment to the timeline. Both sources must be placed.")
            }),
            &["mediaA", "mediaB"],
        ),
        project(
            "compress_audio",
            "Compress speech and true-peak limit it into a new project WAV. With replace, video clips keep the WAV as linked sound (audioSrc in TSX). Standalone audio items switch to the WAV.",
            json!({
                "media": media, "ceiling": { "type": "number", "minimum": -20, "maximum": 0, "default": -1, "description": "True-peak ceiling of the WAV in dBTP." },
                "replace": boolean("Use the new WAV for the source's timeline audio.")
            }),
            &["media"],
        ),
        project(
            "measure_loudness",
            "Measure integrated LUFS, loudness range, true peak, and mean and maximum volume. Omit media to measure the project mix, including item gain.",
            json!({
                "media": media, "from": from, "to": to
            }),
            &[],
        ),
        project(
            "waveform_image",
            "Return a PNG of the source audio, with the minimum and maximum sample per column. Use it to locate speech, pauses or transients before editing.",
            json!({
                "media": media, "width": integer("Image width, default 1600."), "height": integer("Image height, default 200."), "from": from, "to": to
            }),
            &["media"],
        ),
        project(
            "waveform_levels",
            "Measure normalized peak and RMS amplitudes (0–1), plus RMS in dBFS, in evenly spaced windows.",
            json!({
                "media": media, "points": integer("Number of windows, default 200."), "from": from, "to": to
            }),
            &[],
        ),
        project(
            "process_audio",
            "Clean voice or separate vocals and music into labeled WAV assets in the project. Audio processing stays on this Mac. Separation and echo reduction need audio separate --setup. Use place or replace only for whole sources.",
            json!({
                "media": media, "workflow": choices(&["voice-cleanup", "remove-music", "split-vocals"], "Processing workflow."),
                "deecho": boolean("Reduce echo on the voice. For a split, apply echo reduction to the vocal stem."), "from": from, "to": to,
                "place": boolean("Place stems in sync and silence the original."), "replace": boolean("Switch clips to the clean voice.")
            }),
            &["media", "workflow"],
        ),
        project(
            "export_video",
            "Export a video, GIF, or editable timeline from the saved project. Video exports can normalize/limit audio, write edited caption cues as SRT, or omit burned captions for a clean picture. Set noWait to false for GIF, timeline XML, a watermark, or an extended codec. Video export reports mid-speech joins without blocking.",
            merged(json!({
                "out": out, "resolution": choices(&["480p", "720p", "1080p", "4k"], "Short-side resolution preset, preserving the project aspect ratio."),
                "size": string("Explicit WIDTHxHEIGHT instead of a preset."), "frameRate": integer("Output frame rate. Omit to keep the project frame rate, or use 10 fps for GIF."),
                "format": choices(&["mp4", "mov", "webm", "mkv", "gif", "fcpxml", "premiere", "xml", "edl", "otio"], "Format matching the output extension. Premiere writes .xml."),
                "codec": choices(&["auto", "h264", "hevc", "pro_res", "av1", "vp9"], "Video codec override, otherwise chosen from the output extension."),
                "from": from, "to": to, "bitrate": integer("Video Mbps, instead of a quality preset."),
                "quality": choices(&["very low", "low", "medium", "high", "very high"], "Video quality preset, default high."),
                "targetLufs": { "type": "number", "minimum": -36, "maximum": 0, "description": "Optional integrated loudness target in LUFS." },
                "limiterCeilingDbtp": { "type": "number", "minimum": -20, "maximum": 0, "description": "Optional true-peak limiter ceiling in dBTP." },
                "srt": boolean("Write a sibling .srt subtitle file from the edited visible caption track."),
                "clean": boolean("Export video without burned-in timeline captions; the SRT sidecar is unaffected."),
                "colors": integer("GIF palette limit: 64, 128, or 256 (default)."),
                "dither": choices(&["none", "floyd-steinberg", "atkinson"], "GIF dithering, default Floyd-Steinberg."),
                "watermark": boolean("Draw a Plastic watermark on exported frames."),
                "noMattes": boolean("Skip preparing missing behind-subject mattes."),
                "noWait": boolean("Return a persistent job immediately for standard unwatermarked video. Set false for other exports.")
            }), crate::delivery_cmd::mcp_props()),
            &["out"],
        ),
        standalone(
            "job_status",
            "Read an export job. Wait for its result or set wait to false to return immediately.",
            json!({ "job_id": string("ID returned by an export."), "wait": boolean("Wait for a terminal result, up to 40 seconds.") }),
            &["job_id"],
        ),
        standalone(
            "cancel_job",
            "Stop a running export and leave the destination unchanged.",
            json!({ "job_id": string("ID returned by an export.") }),
            &["job_id"],
        ),
        project(
            "open_in_app",
            "Open or wake the project in its own Plastic window without changing focus by default. Use app_context to see when the window is ready.",
            json!({
                "at": number("Optional initial timeline second."),
                "focus": boolean("Bring this project to the front. Default false.")
            }),
            &[],
        ),
        editor(
            "seek",
            "Move the open editor's playhead in timeline seconds. Does not change the saved edit.",
            json!({ "seconds": number("Timeline second.") }),
            &["seconds"],
        ),
        editor(
            "play",
            "Start playback of this project in its open editor window, optionally at a supported preview rate.",
            json!({ "rate": rate_schema() }),
            &[],
        ),
        editor(
            "pause",
            "Pause this project's open editor window and return its state.",
            json!({}),
            &[],
        ),
        editor(
            "screenshot",
            "Return a PNG of this project's open editor window, including the timeline and controls. macOS Screen Recording permission is required.",
            json!({}),
            &[],
        ),
        project(
            "generate_voice",
            "Narrate text, register the generated audio and place it on the timeline. engine say uses a macOS system voice; engine elevenlabs uses a natural ElevenLabs voice (pick one with search_voices engine elevenlabs). Prefer elevenlabs for voiceovers people will hear.",
            json!({
                "text": string("What to say."), "voice": string("say: exact system voice name. elevenlabs: voice_id or part of a voice name."), "start": number("Timeline second, default 0."),
                "track": string("Audio track id or name; if omitted, use a Narration track."), "captions": boolean("Add word-timed captions."),
                "engine": { "type": "string", "enum": ["say", "elevenlabs"], "description": "Default say." },
                "model": string("ElevenLabs model: eleven_multilingual_v2 (default), eleven_v3 (expressive, reads tags like [excited] or [laughs]), eleven_flash_v2_5."),
                "speed": number("ElevenLabs speed, 0.7 to 1.2."), "stability": number("ElevenLabs stability 0 to 1; lower is more expressive."),
                "style": number("ElevenLabs style exaggeration 0 to 1.")
            }),
            &["text"],
        ),
        standalone(
            "list_voices",
            "List voices for generate_voice: installed macOS system voices, or with engine elevenlabs your ElevenLabs voices and its shared library. Filter by part of the name or a locale such as en or en_GB.",
            json!({
                "search": string("Part of the voice name; ElevenLabs also matches descriptions and labels such as indian male energetic."), "language": string("Language or locale."),
                "engine": { "type": "string", "enum": ["say", "elevenlabs"], "description": "Default say." }
            }),
            &[],
        ),
        standalone(
            "search_voices",
            "Search voices that generate_voice can use: installed macOS voices, or with engine elevenlabs your ElevenLabs voices and its shared library (match accent, age, tone or use case, e.g. young indian male energetic ad).",
            json!({
                "query": string("Part of a voice name, case-insensitive; ElevenLabs also matches descriptions and labels."),
                "engine": { "type": "string", "enum": ["say", "elevenlabs"], "description": "Default say." },
                "language": string("Language or locale, such as en or en_GB."),
                "limit": integer("Maximum number of results, default 25.")
            }),
            &[],
        ),
        project(
            "generate_music",
            "Synthesize a local instrumental bed and place it on the Music track. Choose a preset mood and keep the volume low under speech.",
            json!({
                "mood": choices(&["calm", "upbeat", "tense"], "Music preset."), "start": number("Timeline start second, default 0."),
                "to": number("Timeline end second, default project end."), "bpm": number("Override the preset tempo."),
                "volume": integer("Percent, default 25.")
            }),
            &["mood"],
        ),
        project(
            "generate_sfx",
            "Synthesize one local sound effect and place it on the SFX track at the requested beat.",
            json!({
                "kind": choices(&["whoosh", "riser", "hit", "click", "pop", "ding"], "Effect preset."),
                "start": number("Timeline second, default 0."), "durationSeconds": number("Duration override; defaults to the natural length."),
                "volume": integer("Percent, default 80.")
            }),
            &["kind"],
        ),
        standalone(
            "docs",
            "Read the built-in Markdown for a command or technique, or omit topic to list topics. Start with skill or source to learn the edit workflow.",
            json!({
                "topic": string("Topic such as source, audio, look, synced-captions, or color-grading.")
            }),
            &[],
        ),
        project(
            "generate_image",
            "Generate or edit a still with the local Codex login and place it on the timeline. Waits for the image.",
            json!({
                "prompt": string("Image description or edit instructions."),
                "start": number("Timeline start in seconds."),
                "end": number("Timeline end in seconds; omit when specifying duration."),
                "duration": number("Length in seconds; defaults to 5 without end."),
                "aspect": choices(&crate::generate::IMAGE_ASPECTS, "Image aspect ratio; defaults to the closest canvas ratio."),
                "image": string("Media id, name, or file path to an image to edit."),
                "track": string("Target video track id or name."),
                "name": string("Display name of the generated still.")
            }),
            &["prompt", "start"],
        ),
        standalone("list_recipes", "List the local recipes and their required inputs.", json!({}), &[]),
        project(
            "read_recipe",
            "Read a text file, picture, or directory listing from a project's installed recipe.",
            json!({ "path": string("Path under recipe/, including recipe/ itself.") }),
            &["path"],
        ),
        project(
            "write_recipe",
            "Write a whole text or JSON output under recipe/. Does not replace kit files or inputs.",
            json!({ "path": string("Recipe output path."), "content": string("Whole file contents.") }),
            &["path", "content"],
        ),
        project(
            "proxy_status",
            "Report the state of a video's editing proxy without changing the project.",
            json!({ "media": string("Media id or name.") }),
            &["media"],
        ),
        project(
            "make_proxy",
            "Build an editing proxy without replacing the original. Omit media to proxy all videos.",
            json!({
                "media": string("Media id or name."),
                "res": choices(&["720", "1080", "720p", "1080p"], "Proxy resolution; defaults to 720."),
                "force": boolean("Rebuild an existing proxy.")
            }),
            &[],
        ),
        standalone(
            "import_premiere",
            "Import a native .prproj sequence into a new .plastic bundle without changing the source.",
            json!({
                "file": string("Source .prproj file path."),
                "sequence": string("Sequence name or id, required if there is more than one."),
                "out": string("Output .plastic bundle; defaults to the source name in the project library.")
            }),
            &["file"],
        ),
    ].into_iter().chain(PRO_TOOLS.iter().map(|(_, spec, _)| spec())).collect()
}

pub struct Input<'a>(pub &'a Value);

impl Input<'_> {
    pub(super) fn timeline_window(&self) -> Result<crate::timeline_scope::Window> {
        Ok(crate::timeline_scope::Window {
            from_time: self.num("from_time")?,
            to_time: self.num("to_time")?,
        })
    }

    pub(super) fn verify_options(&self) -> Result<crate::timeline_scope::VerifyOptions> {
        Ok(crate::timeline_scope::VerifyOptions {
            window: self.timeline_window()?,
            no_retakes: self.flag("no_retakes")?,
            script_diff: self.flag("script_diff")?,
            fps: self.u32("export_fps")?,
        })
    }

    pub(super) fn text(&self, k: &str) -> Result<Option<String>> {
        self.0
            .get(k)
            .map(|v| {
                v.as_str()
                    .map(str::to_owned)
                    .with_context(|| format!("{k} must be a string"))
            })
            .transpose()
    }
    pub(super) fn required(&self, k: &str) -> Result<String> {
        self.text(k)?.with_context(|| format!("{k} is required"))
    }
    pub fn path(&self, k: &str) -> Result<Option<PathBuf>> {
        Ok(self.text(k)?.map(|s| PathBuf::from(shellexpand_home(&s))))
    }
    pub fn num(&self, k: &str) -> Result<Option<f64>> {
        self.0
            .get(k)
            .map(|v| {
                v.as_f64()
                    .filter(|n| n.is_finite())
                    .with_context(|| format!("{k} must be a finite number"))
            })
            .transpose()
    }
    pub(super) fn rate(&self) -> Result<Option<plastic_core::preview_rate::PreviewRate>> {
        self.num("rate")?
            .map(plastic_core::preview_rate::PreviewRate::try_from)
            .transpose()
            .context("invalid playback rate")
    }
    pub fn numbers(&self, k: &str) -> Result<Vec<f64>> {
        let Some(v) = self.0.get(k) else {
            return Ok(vec![]);
        };
        v.as_array()
            .with_context(|| format!("{k} must be an array"))?
            .iter()
            .map(|v| {
                v.as_f64()
                    .filter(|n| n.is_finite())
                    .with_context(|| format!("{k} holds finite numbers"))
            })
            .collect()
    }
    fn u64(&self, k: &str) -> Result<Option<u64>> {
        self.0
            .get(k)
            .map(|v| {
                v.as_u64()
                    .with_context(|| format!("{k} must be a nonnegative integer"))
            })
            .transpose()
    }
    pub fn u32(&self, k: &str) -> Result<Option<u32>> {
        self.u64(k)?
            .map(|n| u32::try_from(n).with_context(|| format!("{k} is too large")))
            .transpose()
    }
    pub fn positive(&self, k: &str) -> Result<Option<usize>> {
        self.u64(k)?
            .map(|v| {
                usize::try_from(v)
                    .ok()
                    .filter(|&v| v > 0)
                    .with_context(|| format!("{k} must be a positive integer"))
            })
            .transpose()
    }
    pub(super) fn flag(&self, k: &str) -> Result<bool> {
        Ok(self
            .0
            .get(k)
            .map(|v| {
                v.as_bool()
                    .with_context(|| format!("{k} must be a boolean"))
            })
            .transpose()?
            .unwrap_or(false))
    }
    fn choice(&self, k: &str, allowed: &[&str]) -> Result<Option<String>> {
        let value = self.text(k)?;
        ensure!(
            value.as_deref().is_none_or(|s| allowed.contains(&s)),
            "{k} must be one of {}",
            allowed.join(", ")
        );
        Ok(value)
    }
    pub(crate) fn project(&self) -> Result<PathBuf> {
        library::resolve_arg(&shellexpand_home(&self.required("project")?))
    }
}

fn voice_engine(a: &Input<'_>) -> Result<crate::VoiceEngine> {
    Ok(match a.choice("engine", &["say", "elevenlabs"])?.as_deref() {
        Some("elevenlabs") => crate::VoiceEngine::Elevenlabs,
        _ => crate::VoiceEngine::Say,
    })
}

fn merged(mut props: Value, extra: Value) -> Value {
    if let (Some(props), Value::Object(extra)) = (props.as_object_mut(), extra) {
        props.extend(extra);
    }
    props
}

type ProTool = (&'static str, fn() -> Value, fn(&Value) -> Result<Vec<Value>>);

/// Pro-effect tools; each lives beside its CLI command.
const PRO_TOOLS: [ProTool; 9] = [
    ("search_stock_images", crate::stock::mcp_spec, crate::stock::mcp_call),
    ("set_effects", crate::fx_cmd::mcp_spec, crate::fx_cmd::mcp_call),
    ("track_media", crate::track_cmd::mcp_spec, crate::track_cmd::mcp_call),
    ("retime_media", crate::retime_cmd::mcp_spec, crate::retime_cmd::mcp_call),
    ("scopes", crate::scopes_cmd::mcp_spec, crate::scopes_cmd::mcp_call),
    ("auto_color", crate::color_cmd::mcp_spec, crate::color_cmd::mcp_call),
    ("audio_effects", crate::audio_edit::mcp_spec, crate::audio_edit::mcp_call),
    ("search_fonts", crate::fonts::search_spec, crate::fonts::search_call),
    ("install_font", crate::fonts::install_spec, crate::fonts::install_call),
];

fn markdown(text: &str) -> Vec<Value> {
    vec![json!({ "type": "text", "text": text })]
}
pub(crate) fn image(file: &Path) -> Result<Value> {
    image_within(file, mcp::IMAGE_BUDGET)
}

pub(crate) fn image_within(file: &Path, budget: usize) -> Result<Value> {
    use std::io::Read;
    let mut input = std::fs::File::open(file)
        .with_context(|| format!("open image {}", file.display()))?;
    let mut header = [0; 8];
    input.read_exact(&mut header)?;
    let mime = if header == *b"\x89PNG\r\n\x1a\n" {
        "image/png"
    } else if header.starts_with(b"\xff\xd8") {
        "image/jpeg"
    } else {
        anyhow::bail!("{} is not a PNG or JPEG", file.display());
    };
    let bytes = if input.metadata()?.len() > budget as u64 {
        resize_mcp_image(file, mime == "image/png", budget)?
    } else {
        let mut bytes = header.to_vec();
        input.read_to_end(&mut bytes)?;
        bytes
    };
    Ok(json!({ "type": "image", "mimeType": mime, "data": mcp::base64(&bytes) }))
}

fn resize_mcp_image(file: &Path, png: bool, budget: usize) -> Result<Vec<u8>> {
    use std::ffi::OsStr;
    ensure!(budget > 0, "MCP image is too large for the response budget");
    let temp = TempDir::new()?;
    let output = temp.0.join(if png { "image.png" } else { "image.jpg" });
    let codec = if png { "png" } else { "mjpeg" };
    let mut percent = 75;
    loop {
        let mut scale = format!(
            "scale=max(1\\,round(iw*{percent}/100)):max(1\\,round(ih*{percent}/100)):flags=area"
        );
        if png {
            scale.push_str(",format=rgba");
        }
        let mut args = vec![
            OsStr::new("-v"), "error".as_ref(), "-y".as_ref(), "-i".as_ref(), file.as_os_str(),
            "-vf".as_ref(), scale.as_ref(), "-frames:v".as_ref(), "1".as_ref(),
            "-threads".as_ref(), "1".as_ref(), "-c:v".as_ref(), codec.as_ref(),
        ];
        if !png {
            args.extend([OsStr::new("-q:v"), "4".as_ref()]);
        }
        args.extend([OsStr::new("-update"), "1".as_ref(), output.as_os_str()]);
        crate::media_tools::ffmpeg(args).context("resize image for MCP reply")?;
        let bytes = std::fs::read(&output)?;
        ensure!(!bytes.is_empty(), "MCP image is empty after resize");
        if bytes.len() <= budget {
            return Ok(bytes);
        }
        ensure!(percent > 1, "MCP image is too large for the response budget");
        percent = (percent * 3 / 4).max(1);
    }
}

fn image_tool(file: &str, command: impl FnOnce(PathBuf) -> Result<Value>) -> Result<Vec<Value>> {
    let temp = TempDir::new()?;
    let path = temp.0.join(file);
    let mut report = command(path.clone())?;
    if let Some(obj) = report.as_object_mut() {
        obj.remove("out");
    }
    let mut out = mcp::text(&report);
    out.push(image(&path)?);
    Ok(out)
}

pub(super) fn rate_schema() -> Value {
    json!({
        "type": "number",
        "enum": plastic_core::preview_rate::PreviewRate::ALL,
        "description": "Preview playback rate for play. Omission preserves the session rate."
    })
}

pub fn dispatch(name: &str, args: &Value) -> Option<Result<Vec<Value>>> {
    if name == "app_command"
        && args.get("rate").is_some()
        && args.get("cmd").and_then(Value::as_str) != Some("play")
    {
        return Some(Err(anyhow::anyhow!("rate is only supported for play")));
    }
    if name == "app_command" && matches!(args["cmd"].as_str(), Some("chat" | "chat_stop" | "chat_status" | "chat_answer")) {
        return Some(app_chat::mcp(Input(args)).map(|report| mcp::text(&report)));
    }
    if let Some((_, _, call)) = PRO_TOOLS.iter().find(|(tool, ..)| *tool == name) {
        return Some(call(args));
    }
    if matches!(
        name,
        "print_timeline"
            | "check_timeline"
            | "apply_timeline"
            | "look"
            | "verify"
            | "preview"
            | "app_context"
            | "app_command"
    ) {
        return None;
    }
    Some(dispatch_new(name, Input(args)))
}

pub(super) fn export_args(a: Input<'_>) -> Result<agent_cli::ExportArgs> {
    let wait = a.0.get("noWait").and_then(Value::as_bool) == Some(false)
        || a.0.get("noWait").is_none() && std::env::var_os("PLASTIC_MCP_TIMEOUT_SECS").is_some();
    let srt_out = a.0.get("_srtOut").and_then(Value::as_str).map(PathBuf::from);
    let mut args = crate::export_formats::mcp_supervisor(export_format_args(a)?, wait)?;
    if srt_out.is_some() {
        args.srt_out = srt_out;
    }
    Ok(args)
}

pub(super) fn check_project_output(dir: &Path, out: &Path) -> Result<()> {
    plastic_render::export::ensure_output_does_not_replace_project_input(&crate::Project::load(dir)?, dir, out)
}

fn export_format_args(a: Input<'_>) -> Result<crate::export_formats::Args> {
    let delivery = crate::delivery_cmd::DeliveryArgs::from_mcp(a.0)?;
    delivery.check()?;
    Ok(crate::export_formats::Args {
        project: a.project()?,
        out: a.path("out")?.context("out is required")?,
        res: a.choice("resolution", &["480p", "720p", "1080p", "4k"])?,
        size: a.text("size")?,
        // Keep this unset for the render worker; the bare CLI's 30 fps is not an MCP default.
        fps: a.u32("frameRate")?,
        codec: a.text("codec")?,
        format: a.choice("format", &["mp4", "mov", "webm", "mkv", "gif", "fcpxml", "premiere", "xml", "edl", "otio"])?,
        from: a.num("from")?,
        to: a.num("to")?,
        bitrate: a.u32("bitrate")?,
        target_lufs: a.num("targetLufs")?,
        limiter_ceiling_dbtp: a.num("limiterCeilingDbtp")?,
        srt: a.flag("srt")?,
        srt_out: a.0.get("_srtOut").and_then(Value::as_str).map(PathBuf::from),
        vtt_out: a.0.get("_vttOut").and_then(Value::as_str).map(PathBuf::from),
        clean: a.flag("clean")?,
        quality: a.choice("quality", &["very low", "low", "medium", "high", "very high"])?,
        no_mattes: a.flag("noMattes")?,
        no_wait: a.flag("noWait")?,
        code_workers: 4,
        include_media: false,
        colors: a.u32("colors")?,
        dither: a.choice("dither", &["none", "floyd-steinberg", "atkinson"])?,
        watermark: a.flag("watermark")?,
        delivery,
    })
}

fn dispatch_new(name: &str, a: Input<'_>) -> Result<Vec<Value>> {
    match name {
        "list_motion_templates" => return Ok(mcp::text(&crate::motion_cmd::list())),
        "create_motion_graphic" => return Ok(mcp::text(&crate::motion_cmd::mcp_create(a)?)),
        _ => {}
    }
    let project = || a.project();
    if name == "stabilize_media" {
        let pro = crate::stabilize_cmd::ProArgs::from_mcp(a.0)?;
        let report = a.flag("report")?;
        let refresh = a.flag("refresh")?;
        let apply_all = a.flag("applyAll")?;
        ensure!(!(report && refresh), "report and refresh cannot be combined");
        ensure!(!(report && apply_all), "report is read-only and cannot be combined with applyAll");
        let strength = a.num("strength")?.unwrap_or(1.0);
        let max_zoom = a.num("maxZoom")?.unwrap_or(1.25);
        ensure!((0.0..=1.0).contains(&strength), "strength must be between 0 and 1");
        ensure!((1.0..=4.0).contains(&max_zoom), "maxZoom must be between 1 and 4");
        let project = project()?;
        let media = a.required("media")?;
        let mode = a.choice("mode", &["lock", "smooth"])?.unwrap_or_else(|| "lock".into());
        let cancel = plastic_media::cancel::Cancel::new();
        let mut last = None;
        let settings = pro.settings(&mode, strength as f32, max_zoom as f32)?;
        let from = a.num("from")?;
        let to = a.num("to")?;
        let report = crate::stabilize_cmd::run_with_cancel(
            &project, &media, crate::stabilize_cmd::Options { settings, report, refresh, apply_all, from, to },
            &cancel,
            |done, total| {
                let percent = (done.saturating_mul(100) / total.max(1)) as u8;
                if last != Some(percent) {
                    crate::mcp_worker::verify_stage(percent);
                    last = Some(percent);
                }
            },
        )?;
        return Ok(mcp::text(&report));
    }
    let editor = || -> Result<Option<PathBuf>> {
        a.text("project")?.map(|p| library::resolve_arg(&shellexpand_home(&p))).transpose()
    };
    let media = || a.required("media");
    let audio = |cmd| run(Cmd::Audio { cmd });
    let source = |cmd| run(Cmd::Media { cmd });
    let app = |cmd| run(Cmd::App { cmd });
    let command = match name {
        "generate_image" => return crate::generate::mcp(a.0),
        "list_recipes" | "write_recipe" => return crate::recipes::mcp(name, a.0),
        "proxy_status" => {
            let project = project()?;
            let p = plastic_core::model::Project::load(&project)?;
            let status = crate::proxy_cmd::status(&p, &project, &media()?)?;
            return Ok(mcp::text(&json!({ "proxy_status": status })));
        }
        "make_proxy" => Cmd::Media {
            cmd: MediaCmd::Proxy(crate::proxy_cmd::ProxyArgs {
                project: project()?,
                media: a.text("media")?.into_iter().collect(),
                res: a.choice("res", &["720", "1080", "720p", "1080p"])?.unwrap_or_else(|| "720".into()),
                force: a.flag("force")?,
                remove: false,
                prune: false,
            }),
        },
        "import_premiere" => Cmd::Project {
            cmd: agent_cli::ProjectCmd::ImportPremiere(crate::premiere_cmd::PremiereArgs {
                input: a.path("file")?.context("file is required")?,
                sequence: a.text("sequence")?,
                out: a.path("out")?,
            }),
        },
        "docs" => return Ok(markdown(&crate::docs::get(a.text("topic")?.as_deref())?)),
        "list_projects" => {
            let mut report = run(Cmd::Projects {
                root: a.path("root")?,
            })?;
            let search = a.text("search")?.unwrap_or_default().to_lowercase();
            let rows = report["projects"]
                .as_array_mut()
                .context("project listing")?;
            rows.retain(|row| {
                row["name"]
                    .as_str()
                    .is_some_and(|v| v.to_lowercase().contains(&search))
            });
            let total = rows.len();
            rows.truncate(a.positive("limit")?.unwrap_or(50));
            report["total"] = json!(total);
            return Ok(mcp::text(&report));
        }
        "create_project" => Cmd::Project {
            cmd: agent_cli::ProjectCmd::Create {
                name: a.required("name")?,
                out: a.path("out")?,
                open: a.flag("open")?,
                focus: a.flag("focus")?,
                width: a.u32("width")?,
                height: a.u32("height")?,
                fps: a.u32("fps")?,
            },
        },
        "verify_timeline" => {
            let fix_joins = a.flag("fixJoins")?;
            let allow_heal = a.flag("allowHeal")?;
            ensure!(!allow_heal || fix_joins, "allowHeal requires fixJoins");
            Cmd::Verify { project: project()?, fix_joins, allow_heal, options: a.verify_options()? }
        }
        "remove_words" => {
            let fillers = a.0.get("fillers").is_none() || a.flag("fillers")?;
            let retakes = a.flag("retakes")?;
            let words = a.text("words")?;
            ensure!(fillers || retakes, "select fillers, retakes, or both");
            ensure!(words.is_none() || fillers, "words requires fillers");
            let options = crate::jumpcut::Options {
                project: project()?,
                silence_db: plastic_media::silence::DEFAULT_SILENCE_DB,
                min_silence: 0.35,
                pad: 0.1,
                retakes,
                fillers,
                words,
                snap_joins: false,
                allow_heal: false,
                dry_run: a.flag("dryRun")?,
            };
            return Ok(mcp::text(&crate::jumpcut::run(options, false)?));
        }
        "timeline_history" => Cmd::History {
            project: project()?,
        },
        "undo_timeline" => Cmd::Undo {
            project: project()?,
            rev: a.u64("rev")?,
        },
        "list_media" => Cmd::Media {
            cmd: MediaCmd::Ls {
                project: project()?,
                all: true,
            },
        },
        "add_media" => {
            let mut paths = match a.0.get("paths") {
                Some(v) => v
                    .as_array()
                    .context("paths must be an array")?
                    .iter()
                    .map(|v| v.as_str().map(str::to_owned).context("paths holds strings"))
                    .collect::<Result<Vec<_>>>()?,
                None => vec![],
            };
                if let Some(file) = a.text("file")? {
                    ensure!(a.0.get("paths").is_none(), "give file or paths, not both");
                paths.push(file);
            }
            ensure!(!paths.is_empty(), "file or paths is required");
            let id = a.text("id")?;
            ensure!(
                id.is_none() || paths.len() == 1,
                "id can only be given for one file"
            );
            let p = project()?;
            let track = a.text("track")?;
            let at = a.num("at")?.unwrap_or(0.0);
            let still = a.num("still")?.unwrap_or(5.0);
            let mut paths = paths
                .into_iter()
                .map(|file| PathBuf::from(shellexpand_home(&file)));
            let result = source(MediaCmd::AddCli(crate::media_tools::AddArgs {
                project: p,
                file: paths.next().expect("at least one file"),
                files: paths.collect(),
                id,
                track,
                at,
                still,
                no_copy: false,
                copy: a.flag("copy")?,
                no_proxy: a.flag("noProxy")?,
                proxy_later: a.flag("proxyLater")?,
                no_wait: false,
                res: None,
                fps: None,
                download: Default::default(),
            }))?;
            ensure!(result["ok"] != false, "some media could not be added:\n{}", serde_json::to_string_pretty(&result)?);
            return Ok(mcp::text(&if result.get("added").is_some() {
                result
            } else {
                json!({ "added": [result] })
            }));
        }
        "proxy_job_status" => return Ok(mcp::text(&crate::media_tools::proxy_job_status(&a.required("job_id")?)?)),
        "download_media" => {
            let url = a.required("url")?;
            ensure!(
                url.starts_with("http://") || url.starts_with("https://") || url.starts_with("file:///"),
                "url must be an HTTP(S) or local file URL"
            );
            let max_height = a.u32("maxHeight")?;
            ensure!(max_height != Some(0), "maxHeight must be positive");
            return Ok(mcp::text(&source(MediaCmd::Add {
                project: project()?,
                file: url.into(),
                files: vec![],
                id: None,
                track: None,
                at: 0.0,
                still: 5.0,
                copy: false,
                no_copy: false,
                download: agent_cli::DownloadOptions {
                    audio_only: a.flag("audioOnly")?,
                    max_height,
                    ..Default::default()
                },
            })?));
        }
        "capture_web_page" => {
            let p = if a.0.get("project").is_some() {
                Some(project()?)
            } else {
                None
            };
            if let Some(p) = &p {
                crate::Project::load(p)?;
            }
            let tmp = TempDir::new()?;
            let mut out = a.path("out")?;
            let ephemeral = out.is_none() && p.is_none();
            if ephemeral {
                out = Some(tmp.0.join("capture.png"));
            }
            let mut report = run(Cmd::Capture {
                urls: vec![a.required("url")?],
                out,
                project: p,
                full_page: a.flag("fullPage")?,
                public_only: false,
                full_motion: a.flag("fullMotion")?,
                selector: a.text("selector")?,
                width: a.u32("width")?.unwrap_or(1440),
                height: a.u32("height")?.unwrap_or(900),
                scale: a.num("scale")?.unwrap_or(2.0) as f32,
                theme: a
                    .choice("theme", &["light", "dark", "force-dark"])?
                    .unwrap_or_else(|| "light".into()),
                wait: a.num("wait")?.unwrap_or(0.0) as f32,
            })?;
            let content = image(Path::new(
                report["path"].as_str().context("capture image path")?,
            ))?;
            if ephemeral {
                report
                    .as_object_mut()
                    .expect("capture report")
                    .remove("path");
            }
            let mut result = mcp::text(&report);
            result.push(content);
            return Ok(result);
        }
        "probe_media" => Cmd::Media {
            cmd: MediaCmd::Probe {
                project: project()?,
                media: media()?,
            },
        },
        "detect_scenes" => Cmd::Media {
            cmd: MediaCmd::Scenes {
                file: project()?,
                media: Some(media()?),
                threshold: a.num("threshold")?.unwrap_or(0.3),
            },
        },
        "detect_silence" => Cmd::Audio {
            cmd: AudioCmd::Silence {
                project: project()?,
                media: media()?,
                threshold: a.num("thresholdDb")?.unwrap_or(f64::from(plastic_media::silence::DEFAULT_SILENCE_DB)) as f32,
                min: a.num("minDuration")?.unwrap_or(0.35) as f32,
            },
        },
        "detect_beats" => Cmd::Audio {
            cmd: AudioCmd::Beats {
                project: project()?,
                media: media()?,
                from: a.num("from")?,
                to: a.num("to")?,
                every: a.u32("every")?.unwrap_or(1).max(1),
                markers: a.flag("markers")?,
                pulse: a.text("pulse")?.map(Into::into),
                amount: a.num("amount")?.unwrap_or(0.1) as f32,
            },
        },
        "measure_frame" => {
            let area = match a.text("box")? {
                Some(t) => t.split(',').map(|n| n.trim().parse::<u32>().context("box is x,y,width,height")).collect::<Result<Vec<_>>>()?,
                None => vec![],
            };
            let threshold = a.u32("threshold")?.map(|t| u8::try_from(t).context("threshold is 0 to 255")).transpose()?.unwrap_or(24);
            let file = agent_cli::project_media(project()?, Some(&media()?))?;
            let report = crate::media_inspect::measure(&file, a.num("at")?.unwrap_or(0.0), &area, threshold, a.text("points")?.as_deref())?;
            return Ok(mcp::text(&report));
        }
        "grab_frame" => {
            return image_tool("frame.png", |out| {
                source(MediaCmd::Grab {
                    file: project()?,
                    media: Some(media()?),
                    out: Some(out),
                    options: crate::media_inspect::GrabOptions {
                        at: a.num("at")?,
                        // Like the reference editor's grab_frame: width is an optional positive integer; omitted means native size.
                        width: match a.u32("width")? {
                            Some(0) => anyhow::bail!("width must be a positive integer"),
                            w => w,
                        },
                        ..Default::default()
                    },
                })
            });
        }
        "filmstrip" => {
            return image_tool("filmstrip.png", |out| {
                let (count, every, at) = (a.positive("count")?, a.num("every")?, a.numbers("at")?);
                ensure!(a.0.get("at").is_none() || !at.is_empty(), "at must contain at least one source second");
                ensure!(
                    usize::from(count.is_some())
                        + usize::from(every.is_some())
                        + usize::from(!at.is_empty())
                        <= 1,
                    "give only one of count, every or at"
                );
                source(MediaCmd::Filmstrip {
                    file: project()?,
                    media: Some(media()?),
                    count,
                    every,
                    at,
                    columns: a.positive("columns")?,
                    width: a.u32("tileWidth")?.unwrap_or(320),
                    out: Some(out),
                })
            });
        }
        "matte_media" => {
            let out = a.path("out")?;
            let ephemeral = out.is_none();
            let subject = match a.choice("subject", &["person", "object"])?.as_deref() {
                Some("object") => agent_cli::SubjectKind::Object,
                Some("person") | None => agent_cli::SubjectKind::Person,
                Some(_) => unreachable!(),
            };
            let args = agent_cli::MatteArgs {
                project: project()?,
                media: Some(media()?),
                from: a.num("from")?,
                to: a.num("to")?,
                out,
                fast: a.flag("fast")?,
                force: a.flag("force")?,
                occlusion: a.flag("occlusion")?,
                subject,
            };
            let mut report = crate::media_inspect::matte_for_mcp(args, a.flag("cutout")?)?;
            let file = PathBuf::from(report["out"].as_str().context("matte output path")?);
            if file.extension().is_some_and(|ext| ext == "png") {
                let _scratch = ephemeral.then(|| TempDir(file.parent().expect("temporary output directory").to_owned()));
                if ephemeral {
                    report.as_object_mut().expect("matte report").remove("out");
                }
                let mut content = mcp::text(&report);
                content.push(image(&file)?);
                return Ok(content);
            }
            return Ok(mcp::text(&report));
        }
        "transcribe_media" => Cmd::Audio {
            cmd: AudioCmd::Transcribe(agent_audio::TranscribeArgs {
                project: project()?,
                media: media()?,
                format: a
                    .choice("format", &["text", "words", "json", "srt", "vtt"])?
                    .unwrap_or_else(|| "words".into()),
                language: a.text("language")?.unwrap_or_else(|| "auto".into()),
                timeline: a.flag("timeline")?,
                force: a.flag("force")?,
                from: a.num("from")?,
                to: a.num("to")?,
            }),
        },
        "search_transcript" => Cmd::Audio {
            cmd: AudioCmd::Search {
                project: project()?,
                phrase: a.required("phrase")?,
            },
        },
        "caption_from_transcript" => {
            let report = audio(AudioCmd::Captions(agent_audio::CaptionArgs {
                project: project()?,
                words: a.positive("wordsPerCaption")?.unwrap_or(6),
                preset: a.text("preset")?.unwrap_or_else(|| plastic_render::caption::NEW_CAPTION_PRESET.into()),
                language: a.text("language")?.unwrap_or_else(|| "auto".into()),
                name: a.text("trackName")?,
                apply: a.flag("apply")?,
            }))?;
            return Ok(if let Some(source) = report["source"].as_str() {
                markdown(source)
            } else {
                mcp::text(&report)
            });
        }
        "measure_loudness" => Cmd::Audio {
            cmd: AudioCmd::Loudness {
                project: project()?,
                media_arg: None,
                media: a.text("media")?,
                from: a.num("from")?,
                to: a.num("to")?,
            },
        },
        "waveform_image" => {
            return image_tool("waveform.png", |out| {
                audio(AudioCmd::Waveform {
                    project: project()?,
                    media: media()?,
                    out: Some(out),
                    width: a.u32("width")?.unwrap_or(1600),
                    height: a.u32("height")?.unwrap_or(200),
                    from: a.num("from")?,
                    to: a.num("to")?,
                })
            });
        }
        "waveform_levels" => Cmd::Audio {
            cmd: AudioCmd::Levels {
                project: project()?,
                media_arg: None,
                media: a.text("media")?,
                points: a.positive("points")?.unwrap_or(200),
                from: a.num("from")?,
                to: a.num("to")?,
            },
        },
        "process_audio" => Cmd::Audio {
            cmd: AudioCmd::Process(agent_audio::ProcessArgs {
                project: project()?,
                media: media()?,
                workflow: a
                    .choice(
                        "workflow",
                        &["voice-cleanup", "remove-music", "split-vocals"],
                    )?
                    .context("workflow is required")?,
                deecho: a.flag("deecho")?,
                from: a.num("from")?,
                to: a.num("to")?,
                place: a.flag("place")?,
                replace: a.flag("replace")?,
            }),
        },
        "sync_audio" => Cmd::Audio {
            cmd: AudioCmd::Sync(crate::audio_edit::SyncArgs {
                project: project()?,
                media_a: a.required("mediaA")?,
                media_b: a.required("mediaB")?,
                apply: a.flag("apply")?,
            }),
        },
        "compress_audio" => Cmd::Audio {
            cmd: AudioCmd::Compress(crate::audio_edit::CompressArgs {
                project: project()?,
                media: media()?,
                ceiling: a.num("ceiling")?.unwrap_or(-1.0),
                replace: a.flag("replace")?,
            }),
        },
        "export_video" => return Ok(mcp::text(&crate::export_formats::mcp_render(export_format_args(a)?)?)),
        "open_in_app" => Cmd::App {
            cmd: AppCmd::Open {
                project: project()?,
                at: a.num("at")?,
                focus: a.flag("focus")?,
            },
        },
        "seek" => return Ok(mcp::text(&agent_cli::seek(
            &crate::app_windows::target(editor()?)?,
            a.num("seconds")?.context("seconds is required")?,
        )?)),
        "play" => Cmd::App {
            cmd: AppCmd::Play {
                project: editor()?,
                rate: a.rate()?,
            },
        },
        "pause" => Cmd::App {
            cmd: AppCmd::Pause {
                project: editor()?,
            },
        },
        "screenshot" => {
            return image_tool("editor.png", |out| {
                app(AppCmd::Screenshot {
                    project: editor()?,
                    out,
                })
            });
        }
        "generate_voice" => Cmd::Voice {
            project: project()?,
            text: a.required("text")?,
            at: a.num("start")?.unwrap_or(0.0),
            voice: a.text("voice")?,
            track: a.text("track")?,
            captions: a.flag("captions")?,
            engine: crate::VoiceEngineArgs {
                engine: voice_engine(&a)?,
                model: a.text("model")?,
                speed: a.num("speed")?,
                stability: a.num("stability")?,
                style: a.num("style")?,
            },
        },
        "list_voices" => Cmd::Voices {
            search: a.text("search")?,
            language: a.text("language")?,
            engine: voice_engine(&a)?,
            limit: 25,
        },
        "search_voices" => {
            let search = a.text("query")?;
            let language = a.text("language")?;
            ensure!(
                [&search, &language].into_iter().flatten().any(|s| !s.trim().is_empty()),
                "provide a voice query or language"
            );
            let limit = a.positive("limit")?.unwrap_or(25);
            let mut report = run(Cmd::Voices { search, language, engine: voice_engine(&a)?, limit })?;
            report["voices"].as_array_mut().context("voice listing")?
                .truncate(limit);
            return Ok(mcp::text(&report));
        }
        "generate_music" => Cmd::Music {
            project: project()?,
            mood: a
                .choice("mood", &["calm", "upbeat", "tense"])?
                .context("mood is required")?,
            from: a.num("start")?.unwrap_or(0.0),
            to: a.num("to")?,
            bpm: a.num("bpm")?,
            volume: a.u32("volume")?.unwrap_or(25),
        },
        "generate_sfx" => Cmd::Sfx {
            project: project()?,
            kind: a
                .choice("kind", &["whoosh", "riser", "hit", "click", "pop", "ding"])?
                .context("kind is required")?,
            at: a.num("start")?.unwrap_or(0.0),
            duration: a.num("durationSeconds")?,
            volume: a.u32("volume")?.unwrap_or(80),
        },
        _ => anyhow::bail!("unknown tool {name}"),
    };
    Ok(mcp::text(&run(command)?))
}

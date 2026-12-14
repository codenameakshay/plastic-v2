# Export a video file

## Export from the saved project

```sh
plastic export ./demo.plastic final
plastic export ./demo.plastic review.webm --format webm --from 1 --to 2.5
plastic export ./demo.plastic archive --format mkv --quality "very high"
```

The first command writes `final.mp4`. By default, `export` uses 30 fps and
the preset for the project's aspect, such as 1920×1080 for 16:9 or
1280×960 for 4:3. A custom aspect keeps its saved dimensions. The second
command writes only the specified range. The third adds the `.mkv` extension.
`render` still defaults to the saved canvas dimensions and frame rate.

A bare CLI export uses 30 fps, even if the project uses a different rate.
For 1080p60 delivery, pass `--size 1920x1080 --fps 60`. If you omit `--fps`
for a non-30 fps project, the CLI prints one warning on stderr. Use
`render` to keep a canvas rate outside the `--fps` presets (24, 25, 30,
50, or 60).
The editor's Export dialog starts at 1080p with Auto frame rate. Choose
Same as project to keep the canvas dimensions and frame rate, or choose a
delivery preset such as YouTube 1080p60. Plastic remembers the delivery settings
per project. MCP `export_video` keeps the canvas frame rate unless you set
`frameRate`.

To normalize the rendered mix and limit its true peak, pass both targets:

```sh
plastic export ./demo.plastic final.mp4 --target-lufs -14 --limiter-ceiling-dbtp -1
```

The loudness target accepts −36 to 0 LUFS. The optional limiter ceiling accepts
−20 to 0 dBTP. Either option enables audio processing; omitting both preserves
the timeline mix. The result includes final integrated loudness and true peak
when processing is enabled. MCP `export_video` uses `targetLufs` and
`limiterCeilingDbtp` with the same ranges.

Timeline captions are burned into the video by default. Use `--clean` to export
the picture without them. `--srt` writes a sibling `.srt` file from the edited
visible caption track, clipped to the exported time range. For a clean video
with a separate subtitle file:

```sh
plastic export ./demo.plastic final.mp4 --clean --srt
plastic export ./demo.plastic final.mp4 --clean --vtt
plastic export ./demo.plastic final.mp4 --clean --subtitle-track
```

`--vtt` writes the same cues as a sibling WebVTT file. `--subtitle-track` muxes
them into an MP4 or MOV as a soft `mov_text` subtitle track that players can
switch on and off; it refuses an export range with no visible caption.
MCP `export_video` accepts the same `clean`, `srt`, `vtt` and `subtitleTrack`
flags. These options apply to video exports, not GIFs or editable timeline
exports. Sidecars and subtitle tracks need a synchronous export: omit
`--no-wait` on the CLI or set `noWait: false` in MCP.

## Export an editable timeline

```sh
plastic export ./demo.plastic edit.fcpxml
plastic export ./demo.plastic edit.xml --format premiere --include-media
plastic export ./demo.plastic edit.edl --format edl
plastic export ./demo.plastic edit.otio --format otio
```

Import the FCPXML in Final Cut Pro or DaVinci Resolve. Import the XML in Premiere Pro.
Plastic writes editable picture and audio cuts with source trims and timeline positions.
It also writes stills and markers. Cuts align to the project frame rate unless you pass `--fps`.
Check the returned warnings for items or effects that did not transfer.

Plastic links to the original files by default. Use `--include-media` to copy the referenced files into a sibling `.media` folder.
If you move that folder, relink the sequence in the destination editor. An export with media needs a new XML path.
Over MCP, use `export_video` with `noWait: false` and `format: "fcpxml"` or `format: "premiere"`.
Use the CLI to include media.

A CMX3600 EDL holds the first video lane and the first two audio lanes. Every
event uses the `AX` reel with `* FROM CLIP NAME` and `* SOURCE FILE` comments for
relinking, and a retimed cut gets an `M2` speed line. OpenTimelineIO JSON keeps
every lane as a track, with gaps, external media references, retimes as
`LinearTimeWarp` and timeline markers. Neither format carries Plastic effects,
audio levels or fades, and a speed ramp exports at its mean rate. A piece that
only holds one frame, such as one split from inside a freeze, exports as
normal-speed video from that frame, without sound. The report's
`warnings` names everything that was dropped or reduced, including the lanes
an EDL cannot hold. Over MCP, set `format: "edl"` or `format: "otio"`.

## Export with a delivery preset

```sh
plastic export ./demo.plastic final.mp4 --preset youtube
plastic export ./demo.plastic deliver.mp4 --preset youtube --preset reel --preset prores
```

A preset sets the container, codec, size, frame rate and bitrate:

| Preset | Output |
| --- | --- |
| `youtube` | MP4, H.264, 1080p short side, project frame rate, 10 Mbps |
| `reel` | MP4, H.264, 1080×1920, 30 fps, 10 Mbps |
| `prores` | MOV, ProRes 422 HQ, project size and frame rate |
| `alpha` | MOV, ProRes 4444 with alpha, project size and frame rate |
| `web-1080p30` | MP4, H.264, 1080p short side, 30 fps, 8 Mbps |

The editor's preset buttons read the same table. With one preset, the output
path must use the preset's extension. Repeat `--preset` to export a batch in one
run: each file is named `<name>-<preset>.<ext>` beside the path you give, such
as `deliver-youtube.mp4` and `deliver-prores.mov`. Plastic refuses colliding
outputs before it renders anything. A preset replaces `--res`, `--size`,
`--fps`, `--format`, `--codec`, `--quality`, `--bitrate` and `--alpha`; other
flags such as `--srt` or `--timecode` apply to every file. MCP `export_video`
takes one preset per call in `presets`.

## Burn in a timecode, add a logo, or keep transparency

```sh
plastic export ./demo.plastic review.mp4 --timecode
plastic export ./demo.plastic review.mp4 --timecode 01:00:00:00
plastic export ./demo.plastic branded.mp4 --watermark-image logo.png,top-right,0.8
plastic export ./demo.plastic branded.mp4 --watermark-image logo.png,40:40:320:120
plastic export ./demo.plastic overlay.mov --alpha
plastic render ./demo.plastic -o overlay.mov --alpha
```

`--timecode` burns `HH:MM:SS:FF` into the bottom centre of every frame. It counts
output frames on the project clock, from `00:00:00:00` or the start you give.
`--watermark-image file[,place][,opacity]` draws an RGB or RGBA PNG over the
picture. `place` is `top-left`, `top-right`, `bottom-left` or `bottom-right`
(the default) at the image's own size with a 4.5% inset, or `x:y:w:h` in output
pixels to scale it into a box. `opacity` runs from 0 to 1 (default 1).
Both are export overlays: the editor viewer does not draw them.

`--alpha` writes ProRes 4444 in a `.mov` (`prores_ks` profile 4, `yuva444p10le`)
with straight alpha, so areas no layer covers stay transparent. It has no
quality or bitrate setting. MCP `export_video` takes `timecode`,
`watermarkImage` and `alpha`; these exports need `noWait: false`.

## Export an animated GIF

```sh
plastic export ./demo.plastic reaction.gif --from 2.03 --to 4.5 --res 480p --fps 15 --colors 64 --dither atkinson
```

A GIF loops and has no audio. Select up to 30 seconds. The first frame samples the exact start of the range.
The resolution presets are 480p (default) and 720p. Use `--size` for exact dimensions.
The frame rates are 5, 10 (default), 15, 20, and 30 fps. GIF stores delays in hundredths of a second.
Set `--colors` to 64, 128, or 256 (default). Set `--dither` to `none`, `floyd-steinberg` (default), or `atkinson`.
Dithering spreads color error across nearby pixels.

Add `--watermark` to a video or GIF to draw “Made with Plastic.” It starts in the bottom-right corner.
Every eight seconds it moves to the top left, top right, and bottom left, then repeats.
The inset is 4.5% of the short side. Placement uses the project clock, even in a range export.
Plastic does not add a watermark unless you ask for one.

## Export from a background editor

If a project is open, use its editor to export the live timeline, including unsaved edits:

```sh
plastic app export review.mp4 ./demo.plastic --no-wait
plastic app context ./demo.plastic --json
```

This does not bring the window forward, open a save dialog, or modify the project on disk. The editor uses the project's canvas size and frame rate. It refuses to overwrite a file or start a second editor export for the same project.

If you omit `--no-wait`, the command returns the finished file and log path. If you pass it, poll `exporting` and match `command_id` in `background_export_result` when the export ends. MCP exposes the same command through `app_command`:

```json mcp
{"name":"app_command","arguments":{"cmd":"export","project":"./demo.plastic","out":"review.mp4","noWait":true}}
```

## Export in the background

The export command reads the saved project, even when its editor is open. Use `--no-wait` to run a detached job:

```sh
plastic export ./demo.plastic background.mp4 --no-wait --json
plastic jobs list --json
plastic jobs status plastic-cli-123-456 --json
```

Replace `plastic-cli-123-456` with the returned `jobId`. The job record reports
the output path, state, progress, and log path. If the job fails, read the
worker log at `logPath` before you retry.
The log names the encoder and reports elapsed time for each render phase.
It records graphics screenshot retries and the render outcome. Use the job
state to see whether Plastic published the output.

`export` uses the same renderer as `render` and waits for completion by
default. It reads the saved project without the editor and sends progress to
stderr. MP4 and MKV use H.264. WebM uses VP9. MOV uses ProRes, or H.264 with a
quality preset.

`--format` must match the extension. If the path has no extension, Plastic adds one. The default is `.mp4`.
Use `--codec auto` or omit `--codec` for the format's default. You can also select a compatible codec:

| Format | Codecs |
| --- | --- |
| MP4 | `h264`, `hevc`, `av1` |
| MOV | `h264`, `hevc`, `pro_res` (`--alpha` for ProRes 4444) |
| MKV | `h264`, `hevc`, `av1`, `vp9` |
| WebM | `vp9`, `av1` |

**HDR.** iPhone HDR video is HLG (BT.2020, `arib-std-b67`). An MP4 HEVC export (`render --codec hevc`, or `export` to `.mp4` with `--codec hevc`) of a timeline that shows HLG video stays HDR: 10-bit HEVC Main10, tagged BT.2020 and HLG, like the iPhone's own clips. Text, images, and SDR clips sit at HDR reference white (HLG 75%), so they do not glare next to the video's highlights. To make one image, text, clip, or code item brighter, set `nits={1000}` on it: its white then shows at up to 1000 nits (HLG 100%), for example for caption images that must read over bright HDR video. Values above 1000 clip at the HLG peak. Only the item's own pixels get brighter: its `dropShadow`, `stroke`, and `glow` stay at reference white. Caption items do not take `nits`; check and apply list it under `unrendered`. Keep full-frame graphics at the default. SDR exports, the editor preview, and `look` ignore `nits`. Adding `--watermark`, `--watermark-image`, or `--timecode`, or exporting to MOV, MKV, WebM, or another codec, writes SDR instead of HDR rather than failing; in SDR, HLG video is tone-mapped like Apple's HDR-to-SDR conversion, matching the editor preview and `look`. Do not convert HLG clips to SDR before importing them. Masks and cutouts on HLG clips fail an MP4 HEVC HDR export; use `--codec h264` for SDR, where they are tone-mapped cleanly.

`--res` accepts `480p`, `720p`, `1080p`, and `4k`. These presets set the short side and preserve aspect. `--fps` sets the output frame rate. `--size` takes exact dimensions, such as `1920x1080`.

`--quality` accepts `very low`, `low`, `medium`, `high` (default), and `very high`. The presets target 2, 5, 10, 20, and 40 Mbps, respectively. Use `--bitrate` instead to set an explicit rate: whole Mbps (`12`), `12M`, or kbps such as `12000k` (rounded to whole Mbps). It accepts 1 to 1000 Mbps.

The renderer prepares mattes for behind-subject items unless you pass `--no-mattes`. Pending items block delivery. Verify and preview the edit before encoding a long export.

`render --from` and `render --to` report speech joins in the rendered range. `verify` checks the full timeline.

`--no-wait` returns a job ID for standard unwatermarked video. Use that ID in `jobs status` or `jobs cancel`. A cancelled job does not create or replace the destination file. GIF, timeline XML, watermark, HEVC in MOV or MKV, VP9 in MKV, and AV1 exports run in the foreground.

Over MCP, `export_video` returns a job if the export takes more than four seconds. Use `noWait: true` to return a job immediately. If you set `noWait: false` or configure `PLASTIC_MCP_TIMEOUT_SECS`, the default call waits and cancels the render on timeout. Pass `job_id` to `job_status` or `cancel_job`. To poll without waiting, pass `wait: false` to `job_status`.
For a foreground-only export, set `noWait: false`. Use `frameRate`, `colors`, `dither`, and `watermark` for the corresponding CLI flags.

One export can run per project across foreground CLI, background jobs, and MCP. Different projects can export at the same time. If a detached worker exits before publication, the next job query reports the failure and removes its staging files.

A background export records code-graphic sandbox boots in its `logPath`.
Each boot names the code media ID, how long it took, and whether it succeeded.
Frames read from the render cache do not start a sandbox.

## Check an overlapping export

Use a long export for this example. Run the second command while the first is still active. It reports that an export is already running. The third can finish because it reads a different project.

```sh
plastic export ./demo.plastic review.mp4 --no-wait
plastic export ./demo.plastic duplicate.mp4
plastic export ./comparison.plastic comparison.mp4
plastic jobs cancel plastic-cli-123-456
```

Replace `plastic-cli-123-456` with the first command's job ID. The last command stops that export without publishing `review.mp4`.

Editor jobs view hook: read `plastic jobs list --json` and display jobs for the current project. Poll the running rows by `jobId`. The CLI keeps job records and logs under `~/Library/Application Support/plastic/jobs`. Use `jobs cancel` to stop a job.

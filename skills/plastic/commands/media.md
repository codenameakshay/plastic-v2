# Project media and source frames

```sh
plastic media ls ./demo.plastic
plastic media add ./demo.plastic interview.mov --id interview
plastic media add ./demo.plastic angle-a.mov angle-b.mov --no-copy
plastic media add ./demo.plastic archive.mov --copy
plastic probe interview.mov
```

`ls` and `list` show all assets, including unused and missing assets. Both accept `--all`, which does not change the result. `TRANSCRIPT` shows the detected language when the transcript is ready, such as `✓ en`. It shows `pending` while recognition runs and `-` when no current transcript is available. Use `--json` for the full transcript, file, and proxy status fields.

Both the CLI and MCP normally reference local originals in place. Use `--copy` or MCP `copy: true` to copy a local original into the project. Both interfaces still copy inputs from temporary folders, Downloads, or the project library when the inputs are outside the project. Links download into the project folder and accept the [download options](download.md).

Use `--track` and `--at` to place the added media. `--still` sets a placed image's duration. With multiple inputs, the result lists added and skipped entries.

`--no-wait` prints the result after posters exist. The command still finishes
waveforms and proxies before it exits. Identical imports reuse the encoded
playback proxy when its size and frame-rate settings match.

Use `--no-proxy` to import without automatic proxy creation. You can build
the proxy later with `media proxy`. Use `--proxy-later` to queue proxy work
for video and get a job ID without waiting for the encode. Still images do
not queue a proxy job. Do not combine the two flags. In MCP, use `noProxy`
or `proxyLater` with `add_media`.

```sh
plastic media add ./demo.plastic screen.mov --no-proxy
plastic media add ./demo.plastic second-angle.mov --proxy-later --json
plastic media proxy-job "$job_id" --json
```

If the video import queued a proxy job, set `job_id` to the returned
`.proxy_status.jobId` before running `media proxy-job`. With one input, the
queued status is at `.proxy_status`; with multiple inputs, each added row has
its own `.added[].proxy_status`. Still-image imports return no `proxy_status`.

A foreground import proxy prints percent and estimated time remaining on
stderr. A queued job saves the same output in its `logPath`. To poll from
MCP, pass the returned `jobId` to `proxy_job_status` as `job_id`.
The status fields are `percent` and `eta_seconds`. The estimate is
`null` until FFmpeg reports its speed.

Both `media add` and `media proxy` default to `--res 1080p` (1920 pixels on
the long edge). `--res 720p` uses 1280 pixels on the long edge. This applies
to portrait and landscape video without enlarging the source. Plastic skips
compatible sources unless you pass `media proxy --force`. Use `--fps` to cap
the proxy frame rate by dropping frames that arrive too close together,
without duplicating frames or retiming those it keeps. Exports always read the original.

## Add a direct link

```sh
plastic media add ./demo.plastic "https://example.com/clip.mp4"
plastic media list ./demo.plastic
```

The downloaded file stays inside the project. The media list shows the new
asset even if you have not placed it on the timeline.

## Inspect source frames

```sh
plastic media probe ./demo.plastic interview
plastic media grab ./demo.plastic interview --at 99 --out last.png
plastic media filmstrip ./demo.plastic interview --at 2.5,0.5,1.5 --columns 2 --tile-width 80 --out strip.png
plastic media levels ./demo.plastic interview --at 2.5
plastic media scenes ./demo.plastic interview --threshold 0.3
```

With two arguments, `grab`, `filmstrip`, and `scenes` take a project and a media ID, file name, or path. They also accept a source path alone. All sampling times are source seconds.

`grab`, `frame`, and `frames` all read pixels from the source. A single frame
defaults to PNG. For a clip shorter than 99 seconds, the `grab` example saves
its last frame. Filmstrip tiles use the order in `--at`, left to right and
then top to bottom. `levels` reports luma deciles from 0 to 1 at `--at`, or
the middle of the source by default.

## Measure pixels in a frame

```sh
plastic media measure ./demo.plastic interview --at 2.5 --box 0,0,1920,1080 --threshold 24 --points "960,540;10,10"
```

`measure` decodes one source frame at native size and reports JSON: the frame
`width` and `height`; `bounds` (x, y, width, height) of the pixels whose luma
is above `--threshold` (0-255, default 24) inside `--box x,y,width,height`
(default the whole frame), or `null` if none; the box's `mean_color` as hex; and
the hex `color` at each `--points "x,y;x,y"` pixel. Use it to find the exact
edges of a picture on a black canvas, or to read a colour from a reference frame.
Over MCP it is `measure_frame` with `media`, `at`, `box` (`"x,y,w,h"`),
`threshold` and `points` (`"x,y;x,y"`). Quote `--points`, because `;` ends a
shell command. For a rounded picture, the box is its outer bounds. Dark edges
below the threshold fall outside it, so lower `--threshold` to include them.

## Reuse scene cuts

Run the same scan twice to read the cached cut times. Use a lower threshold to find smaller changes.

```sh
plastic media scenes ./demo.plastic interview --threshold 0.3
plastic media scenes ./demo.plastic interview --threshold 0.3
plastic media scenes ./demo.plastic interview --threshold 0.00001
```

Plastic caches scene cuts per project, source file, and threshold. If the source changes, Plastic scans it again. A bare file path does not use the project cache.

## Stabilize camera motion

Plastic tracks background points and uses the person matte to exclude the
subject. The analysis runs in a separate process on macOS. It does not change
the source or block the editor. Press Ctrl+C to cancel the CLI command.

```sh
plastic media stabilize ./demo.plastic interview --apply-all --json
plastic media stabilize ./demo.plastic interview --report --json
plastic media stabilize ./demo.plastic interview --report --from 2 --to 4 --json
plastic media stabilize ./demo.plastic interview --refresh --mode smooth --strength 0.8 --max-zoom 1.4 --json
```

`lock` holds the camera still. `smooth` preserves slow motion and reduces
shake. `--strength` ranges from 0 to 1, and `--max-zoom` ranges from 1 to 4.
If full correction needs more zoom, Plastic reduces correction to keep edges
covered. The report counts these frames and lists failed tracks and chosen zoom.
It gives before and after jitter for X and Y translation in pixels, rotation in
degrees, and scale in percent. The after values are predictions from the fitted
camera path. They do not remeasure rendered pixels.

`bandWarp` compares the top and bottom thirds after removing whole-frame
motion. It reports a frame-to-frame RMS in source pixels and the number of
measured pairs. Too few usable background points produce a null value. A
similarity correction cannot remove this difference, so its before and after
values are equal in source units. The indicator does not identify a cause.

Without flags, Plastic reuses the analysis for the source or computes it if
missing. Use `--refresh` to recompute. Use `--report` to read the cache without
analyzing or editing. To report part of the source, add `--from` and `--to`.
The window changes the motion statistics, not the correction or zoom.
`--apply-all` saves one undo step for all clips that use
the source. Clips use the original video for matching frames across renderers.
If the source rotation is stored in metadata, normalize the orientation first.

Set the same property on a clip in TSX, after analyzing its source:

```tsx stabilize-clip.tsx
<clip id="interview" src="interview" start={0} end={4} in={0} stabilize={{"mode":"lock","strength":1.0,"zoom":"auto"}} />
```

Set `maxZoom` in the object to override the default of 1.25. With
`"zoom":"auto"`, Plastic uses the smallest zoom that covers the edges, up to
`maxZoom`. With `"zoom":"manual"`, it always zooms to `maxZoom`. Stabilization runs
before the clip's crop, mirror, border radius, and animated transform.

In the editor, the Clip tab of the Inspector has a Stabilize section for video
clips. It edits the same property: on or off, mode, strength, zoom, and max
zoom. It shows the analysis status of the source, the chosen zoom, and the
before and after jitter. Analyse or Refresh runs the same analysis in the
background, with progress and Cancel. With several clips selected, an edit
changes all of them in one undo step. Apply to all clips of this media works
like `--apply-all`. The viewer's Stabilized/Original chip compares the picture
without stabilization. The comparison is never saved. The timeline marks
stabilized clips with a STAB badge.

MCP tool `stabilize_media` accepts
`{"project":"./demo.plastic","media":"interview","mode":"lock","strength":1,"maxZoom":1.25,"applyAll":true}`.
Use `report: true` with optional `from` and `to` in source seconds. Use
`refresh: true` to recompute.

### Perspective and rolling shutter

```sh
plastic media stabilize ./demo.plastic interview --model perspective --json
plastic media stabilize ./demo.plastic interview --mode smooth --model perspective --rolling-shutter 0.8 --apply-all --json
```

`--model perspective` fits a full perspective transform per frame, so it also
removes the keystone wobble of a handheld shot of a flat surface or a distant
scene. It runs its own tracker and keeps its own cache, so the similarity
analysis does not change. A frame whose perspective fit is unreliable falls
back to a similarity. The report's `models` lists how many frames used the
perspective fit and which frames fell back. Zoom still covers the edges.

`--rolling-shutter` is the sensor readout time as a fraction of a frame, from 0
to 1, as in Resolve and Final Cut. Phones are often near 0.8 at 30 fps. It
straightens the slant that a fast pan gives vertical lines: each row takes the
camera motion of its own readout time. It works with either model and with
`--strength 0`, which fixes the slant without stabilizing. The automatic zoom
also covers the top and bottom rows that this moves. Fast pans track best with
the perspective model.

In TSX: `stabilize={{"mode":"smooth","model":"perspective","rollingShutter":0.8}}`.
MCP `stabilize_media` takes `model` and `rollingShutter` as well.

## Read raw pixels

```sh
plastic media frame ./demo.plastic interview --at 2.5 --crop 0,0,16,12 --format rgb --out -
plastic media frames ./demo.plastic interview --fps 2 --from 2 --count 6 --format gray --out sampled.gray
```

`--crop` takes upright source coordinates. One output dimension preserves aspect. `--filter` selects area, bicubic, or Lanczos resize. Set `--quality` from 0 to 1 for JPEG. Raw formats are `rgb`, `rgba`, and `gray`. Use `--out -` for bytes on stdout.

A run needs `--fps`, `--out`, and either `--count` or `--to`. It starts at `--from` (default 0) and writes raw frames back to back. It can end early at the end of the source. Use `--at` and `--quality` only for a single frame.

`filmstrip` returns a sheet and sample times. Use `--count`, `--every`, or `--at` to choose samples. Without `--out`, it uses a temporary directory.

## Read a rotated clip

If the clip has rotation metadata, measure the crop on the upright frame. A frame run uses RGB unless you set `--format`.

```sh
plastic media frame ./demo.plastic portrait --at 0.5 --crop 7,11,16,12 --format rgb --out portrait.rgb
plastic media frames ./demo.plastic portrait --fps 2 --from 0.5 --count 2 --crop 7,11,16,12 --out portrait-run.rgb
```

## Resize and encode a frame

The first command writes packed RGBA rows. The next two commands encode the same frame at two JPEG quality settings. Higher quality preserves more source detail in this example. The last command sets the PNG height and preserves the source aspect ratio.

```sh
plastic media frame ./demo.plastic interview --at 0.75 --crop 8,8,96,54 --width 44 --filter lanczos --format rgba --out resized.rgba
plastic media frame ./demo.plastic interview --at 0.75 --width 64 --filter area --format jpeg --quality 0.25 --out review-low.jpg
plastic media frame ./demo.plastic interview --at 0.75 --width 64 --filter area --format jpeg --quality 1 --out review-high.jpg
plastic media frame ./demo.plastic interview --at 0.75 --height 36 --filter bicubic --format png --out review.png
```

## Compare source frames on a grid

`sheet` tiles photos and videos with their file names. `--grid` marks tenths of each tile with brighter lines at the halfway points.

```sh
plastic media sheet ./demo.plastic --grid --columns 3 --tile-width 320 --out media.png
```

## Repair a missing source

When source files move, use `relink --folder` to find them by exact file name,
including in subfolders. Plastic skips ambiguous matches and leaves present
media unchanged. Run `verify` after relink to check for missing files.

```sh
plastic media relink ./demo.plastic --folder ./new-location
plastic verify ./demo.plastic
```

To select a replacement yourself, give its path and the media ID.

```sh
plastic media relink ./demo.plastic interview ./new-location/interview.mov
```

## Remove a media record

```sh
plastic media rm ./demo.plastic unused-still
```

Remove timeline items that use a media ID before removing that ID. Another project can reference the source or its playback proxy, so removal keeps both files.

## Make video and still mattes

Apple Vision mattes isolate people in video. On macOS 14 or later, a still-image matte finds the main foreground subject. A hard `--occlusion` matte still looks for a person. By default, a video matte is a silent grayscale H.264 MP4 at the source frame rate. It fits within 1920 × 1080 pixels. The reported `first` is the source second corresponding to matte time zero. `media cutout` makes a transparent PNG, while the top-level `cutout` command adds a person-only copy of a timeline item. For a caption or effect that should sit behind the speaker, see [behind-subject compositing](../techniques/behind-subject-compositing.md).

Without `--out`, `media cutout` writes `./<name>-cutout.png`. For a file outside the project, `media matte` writes `./<name>-matte.png` for a still or `./<name>-matte.mp4` for video. For project media, `media matte` returns a read-only cached PNG or MP4 inside the project. Use `--out` to make a separate delivery you can edit. For a plain image or video file, leave out the project and pass the file path as the only argument to `media matte` or `media cutout`; Plastic then uses a throwaway cache. Deliveries replace existing regular files after rendering succeeds; they cannot replace the source, target a symlink, or go inside the reference editor's or Plastic's library. The one exception is the project folder you pass (for example its `build/` or `media/`); other projects, the library root and a project's `.plastic` state stay protected.

`matte` and `cutout` cache results by source, range, and mode. Use `--force` to recompute a cached result. For video, `--fast` uses Apple Vision's faster model and reuses the mask for identical consecutive frames. It still writes every output frame at its source time. For soft still mattes, `--fast` limits the detector input to 640 pixels on its longest side. It still finds non-person subjects and writes the mask at the usual output size. The JSON field `analysisSize` gives the detector input size before padding. `--occlusion` makes a hard mask and reports the share of frames with a confident subject.

MCP `matte_media` accepts `fast`, `force`, and `occlusion`. If you omit `out`, the reply embeds a still PNG or returns a temporary `.mp4` path for video. To save the video mask elsewhere, set `out` to an `.mp4` or lossless `.mkv` path.

The following examples use the lossless video option. A video matte is a grayscale MKV; a still-image matte is a PNG.

```sh
plastic media matte ./demo.plastic interview --fast --occlusion --from 0.125 --to 0.25 --out mask.mkv
plastic media matte ./demo.plastic interview --fast --occlusion --from 0.125 --to 0.25 --out cached.mkv
plastic media matte ./demo.plastic interview --fast --occlusion --from 1 --to 1.25 --out later.mkv
plastic media matte ./demo.plastic interview --fast --from 0.125 --to 0.25 --out soft.mkv
plastic media matte ./demo.plastic second-camera --fast --occlusion --from 0.125 --to 0.25 --out second-mask.mkv
plastic media matte ./demo.plastic interview --fast --force --occlusion --from 0.125 --to 0.25 --out fresh.mkv
plastic media matte ./demo.plastic portrait --fast --out portrait-mask.png
plastic media cutout ./demo.plastic portrait --fast --out speaker.png
```

### Write an MP4 mask

```sh
plastic media matte ./demo.plastic interview --fast --occlusion --from 0.125 --to 0.25 --out mask.mp4
```

## Check the foreground and background

Use a video and a still with one clearly visible person. In the hard video mask, check that the person is white and the background is black at the requested source time. In the still cutout, check that the person stays opaque and the background is transparent. The cutout keeps the original colors of fully opaque pixels.

```sh
plastic media matte ./demo.plastic interview --fast --occlusion --from 0.125 --to 0.25 --out hard.mkv
plastic media cutout ./demo.plastic portrait --fast --out foreground.png
```

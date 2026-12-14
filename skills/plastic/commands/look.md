# Inspect the composited timeline

```sh
plastic look ./demo.plastic --at 1.2,3.5,18 --width 640 --sheet review.jpg
plastic look ./demo.plastic --range 10,14 --every 0.5 --out frames
plastic look ./demo.plastic --at 4,18 --compare --reference ref.jpg --sheet grade.jpg
plastic look ./demo.plastic --at 7 --format jpeg
```

Times are timeline seconds. When the project is open, `look` renders its live state, including unsaved edits, without moving the playhead, raising the window, or taking focus. If the window is closed or does not answer, it falls back to disk. Without `--at` or `--range`, it uses the live playhead or zero when closed or falling back. The output names the state under `rendered_state` (`live` or `saved`). With `--range`, the CLI samples at one-second intervals unless you set `--every`. Without `--out`, files go in a new temporary directory. The default format is PNG at canvas width. `--sheet` tiles the frames. A time between frames snaps down to the frame an export shows there (so 60.76 s at 24 fps is frame 1458, 60.75 s), and every layer is drawn from that one frame. Each frame in the JSON has `at` (the time you asked for) and `frame_time` (the snapped time).

## Inspect without the editor

```sh
plastic look ./demo.plastic --out closed-review
```

With the project closed, the first frame goes to `closed-review/frame-0.000.png`. It renders the **saved** project without moving the playhead.

If a bound caption matte file is missing, CLI `look` skips that cutout. The
captions that use the front fallback appear in front of the footage. The CLI
names the missing file on stderr and in `matte_fallbacks`. It does not save
this change or replace the matte. Export still requires the matte.

## Measure colour scopes

`scopes` renders one composited frame and derives the PNG plot and the JSON
statistics from the same pixels:

```sh
plastic scopes ./demo.plastic --at 1.2 --kind waveform -o waveform.png --json
plastic scopes ./demo.plastic --at 1.2,3.5 --kind waveform,parade,vectorscope,histogram -o scope.png --json
```

Choose `waveform`, `parade`, `vectorscope` or `histogram`; without `--kind` you
get all four. Each plot is 256×256 with one row per 8-bit level. With several
kinds or times, each file gets a `-<kind>` or `-<time>` suffix. Without `-o`,
only the JSON is written. For each frame the JSON holds `meanLuma`, a 256-bin
`[r, g, b]` `histogram` and the lowest and highest luma in each of the 256
`waveform` columns. The editor's scope panel uses the same binning. MCP `scopes`
returns the JSON and one PNG per kind.

## Auto white balance and auto colour

```sh
plastic color auto ./demo.plastic clip --at 1.2 --mode wb --dry-run
plastic color auto ./demo.plastic clip --at 1.2 --mode color
```

`color auto` renders the item alone at `--at` (default: its middle) and writes
ordinary colour sliders you can see and edit. `wb` sets temperature and tint so
the frame's mean becomes neutral grey; it leaves exposure alone. `color` sets
exposure and contrast so the darkest and brightest 0.5% of the picture land on
black and white. Contrast stops at the editor's +100, so a very flat frame keeps
its midpoint at grey instead of stretching further. Each run replaces only its
own sliders. Without `--dry-run`, Plastic saves the result as one undoable edit.
MCP `auto_color` takes `item`, `at`, `mode` and `dryRun`.

## Compare with a reference video

```sh
plastic look ./demo.plastic --at 0.5,2,4,6,8,10 --against ./reference.mp4 --sheet compare.jpg
plastic look ./demo.plastic --at 1,3 --against ./reference.mp4 --against-offset 0.4 --sheet compare.jpg
```

`--against` takes a video or an image. For each time, `look` also reads the reference's frame at the same time and scales it to the project frame. `--against-offset` is added to each timeline time to get the reference time, for a reference that starts earlier or later. With `--sheet`, the reference row is on top and the project row is below it, with one column for each time. A sheet has up to 10 columns, then wraps into more bands. The reference frames are also saved in `against/` beside the project frames.

Each frame in the JSON has an `against` object with `ssim`, `mad` and `time` (the reference time). `ssim` is the structural similarity of all colour channels: 1 means the same picture, and lower is further off. `mad` is the mean difference per channel from 0 to 255: 0 means the same. A top-level `against.furthest_off` lists the three times with the lowest `ssim`. Fix those times first. These scores compare pixels, so a shifted picture scores low even when it looks close; use the sheet to see why. If the reference has no frame at a time, that frame has an `error` and shows black on the sheet. A reference with another shape is fitted inside the frame with black bars.

MCP `look` takes `against` and `againstOffset`. It then returns the sheet as one image and the scores, instead of single frames.

## Return frames over MCP

Send this call to inspect four times without moving the playhead:

```json mcp
{"name":"look","arguments":{"project":"./demo.plastic","at":[0.5,1.5,2.5,3.5],"width":960}}
```

MCP reports `rendered_state` in the structured result. The combined encoded image data is limited to 4 MiB. Small frames stay PNG. If the images do not fit, Plastic converts larger frames to JPEG and reduces their size as needed. The label on each JPEG gives its delivered dimensions. CLI files are not subject to this budget.

MCP `look` returns at most 24 frames as inline images. For a longer sweep, pass `sheet` (a `.jpg` or `.png` path) to tile up to 200 frames into contact sheets of 24 frames each (`sweep.jpg`, `sweep-2.jpg`, ...), or `out` (a folder) to save up to 200 frames as PNG files. Both return paths in the result. A reply shows at most the first three sheets inline.

`--stats` reports frame measurements. `--compare` saves another version without grades, sliders, or LUTs in `before/`. `--reference` implies statistics and reports a distance to a still or a frame from the reference video. Lower distance is closer by those measurements, not a guarantee that the grade looks better.

Use [media inspection](media.md) for source time and [preview](preview.md) for a playable file.

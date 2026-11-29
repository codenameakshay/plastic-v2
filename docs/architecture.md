# plastic architecture

plastic is a Rust video editor for macOS: an engine, a CLI and MCP server, and a gpui editor window. It builds a project from a recording or an imported bundle, renders it, and exports it with bounded memory and exact A/V sync. A gpui window previews the result. The render rules that plastic matches are in `bundle-semantics.md`.

## Data path

```
.bundle ──import──▶ Project (.plastic/project.json)
                          │
            plan_frame(k) │ audio_segments()
                          ▼
  ffmpeg decoders ──NV12──▶ wgpu compositor ──RGBA──▶ ffmpeg h264_videotoolbox ─┐
  code sidecar ──PNG cache─┘   captions (cosmic-text)                            ├─▶ out.mp4.partial ─rename─▶ out.mp4
  ffmpeg audio decoders ──f32 chunks──▶ mixer ──▶ mix.wav (on disk) ─────────────┘
```

Each stage holds a bounded amount of data, and none of them grows with the length of the timeline.

## Crates

| Crate | Owns | gpui |
|---|---|---|
| `plastic-core` | Time, project model and on-disk format, bundle import, frame/audio plans, edit ops. Pure: it reads files and runs no subprocesses. | free |
| `plastic-media` | Every subprocess: ffprobe index, decoder pool, audio reader and mix, encoder, code-clip sidecar and cache, whisper, silencedetect. | free |
| `plastic-render` | Headless wgpu compositor, caption rasteriser, export orchestration, `look`, `verify`. | free |
| `plastic-cli` | The `plastic` binary (clap). | free |
| `plastic-preview` | The `plastic-preview` binary (gpui + cpal). | **only here** |

`plastic-preview` is not a default member. The gate is `cargo tree -p plastic-cli -e normal | grep -q gpui` must fail. `tools/code-render/` is a Node + Playwright sidecar whose versions are pinned in `package-lock.json`.

## Time

`Time(i64)` counts flicks: 705,600,000 per second. That is exact for whole milliseconds, for 24/25/30/50/60 fps, and for 48 kHz audio. Imported seconds are rounded to whole milliseconds and then converted. f64 durations are never accumulated.

- Output frame `k` is at `k / 60` s. Frame count = `ceil(duration * 60)`, which is 153,050 for the fixture. Audio length = frames × 800 samples, which is 122,440,000.
- An item is active on `[start, end)`. It is also visible at `t == end` if nothing on its track starts at `end`.
- Video source time = `src_in + (t - start)`. The source frame is the one whose PTS is **nearest**, with ties going to the later frame. Times are compared in i128 flicks against the pts index.
- Code clip `time` (seconds) = `src_in + (t - start)`.

## Video

- **Index.** `ffprobe -select_streams v:0 -show_entries packet=pts,flags`, run once per source and cached by fingerprint. It returns pts in presentation order and the keyframe positions.
- **Decoder.** `ffmpeg -nostdin -v error [-hwaccel videotoolbox for HEVC] -noaccurate_seek -ss <kf pts + 0.5 ms> -i SRC -map 0:v:0 -an -sn -dn -fps_mode passthrough -f rawvideo -pix_fmt nv12 pipe:1`. Raw frame `j` is `pts[kf + j]`, which holds because both sources are closed-GOP.
- **Pool.** At most 2 decoders per source.
  - If a decoder already holds the frame, it serves it.
  - If the frame is 0–120 frames ahead of a decoder's position, that decoder decodes forward and drops the frames in between.
  - Otherwise the least-recently-used decoder restarts at the keyframe at or before the frame.
- **Muted video.** A muted video never opens its audio stream. That is what triggers the reference editor's startup hang.
- **Compositor.** wgpu on Metal, with one quad per layer, in gamma space into Rgba8Unorm, with premultiplied "over". The fragment shader does, in order:
  1. NV12 → RGB conversion (BT.709, limited range)
  2. crop UVs
  3. rounded-rect SDF
  4. grade (wheels, then saturation)
  5. opacity
- **Encoder.** `ffmpeg -nostdin -v error -f rawvideo -pix_fmt rgba -s 1920x1080 -r 60 -i pipe:0 -i mix.wav -map 0:v -map 1:a -vf scale=out_color_matrix=bt709:out_range=tv,format=nv12 -c:v h264_videotoolbox -profile:v high -b:v 20M -maxrate 30M -bufsize 40M -g 120 -color_primaries bt709 -color_trc bt709 -colorspace bt709 -color_range tv -c:a aac -b:a 192k -movflags +faststart out.mp4.partial`. On success the file is renamed. stderr is always drained on a thread.
- **Threads.** Decoders feed bounded channels into one render thread, which feeds a bounded channel into the writer thread.

## Audio

`audio_segments()` maps each audible item to `{media, src_start_sample, dst sample range, gain, fades}`. Boundaries are converted to samples once from absolute times.

Each segment gets one ffmpeg reader, `-ss <s> -t <len+0.1> -map 0:a:0 -ac 2 -ar 48000 -f f32le`. Readers are opened lazily in timeline order. Each reader reads exactly `len` samples and zero-pads if the source ends early. The mixer sums 4,800-sample chunks into an f32 WAV on disk.

There is a single mux, and ffmpeg's edit list handles the AAC priming. There is no `-shortest`, no `itsoffset`, and no second mux.

## Code clips

`tools/code-render/render.mjs` speaks JSONL on stdin/stdout:
- `{"op":"open","source","width","height","assets"}`
- `{"op":"frame","time","out"}`
- `{"op":"close"}`

It does the following:
1. esbuild compiles the TSX (automatic JSX runtime) against pinned react/react-dom 19.
2. It calls `Graphic({time, width, height, assets})` **as a plain function**, then renders the returned tree with `createRoot` + `flushSync`.
3. Each image asset is `{url, width, height, kind: "image"}`.
4. The page is transparent, with body `font-family: Inter, sans-serif; color: white` and bundled InterVariable.
5. `Math.random` and `Date` throw.
6. Before capture it awaits `document.fonts.ready` and the image decodes.
7. Capture is `page.screenshot({omitBackground: true})`, using the installed Chrome headless shell.

Frames are cached by content hash: one blob per unique frame, plus one manifest per clip.

## Captions

The fixture only needs the "classic" preset: white text on one line, with no word highlight (see the semantics doc). cosmic-text shapes and rasterises the text in Inter 500, and tiny-skia draws the box. Images are cached per item.

## Preview

`gpui = "=0.2.2"` with `runtime_shaders`, because the Metal Toolchain is missing. A preview thread renders at 960×540 and hands an `Arc<RenderImage>` to `img()`, calling `drop_image` on the previous one. The clock is cpal's output position: the frame shown is samples played / 800.

## AI

- **Transcription.** `whisper-cli` with large-v3-turbo produces word timings.
- **Silence.** `silencedetect`.
- **Retakes.** A repeated sentence opening within 15 s.
- **Edits.** `ripple_delete` cuts every track, so camera, voice, screen and captions stay in sync. Results are proposed with `--dry-run --json`.

## Proof of done

A full export of a copy of My Agents Have Agents must pass all of these:
- ffprobe shows 153,050 frames at 1080p60.
- Audio stays in sync at the start, middle and end.
- Frame samples match `look`.
- Code clips are present.
- Peak RSS is under 1.5 GB.
- The originals' hashes are unchanged.

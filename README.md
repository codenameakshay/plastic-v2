# plastic

A native video editor for macOS, written in Rust and built so coding agents can edit alongside you.

A project is a plain folder with a `project.json`. You can cut it in the editor window, or hand it to Claude Code, Codex or Cursor. They edit the same project through a CLI and an MCP server, check their work frame by frame, and export it. The open editor picks up their changes as they land. Rendering runs on the GPU through wgpu and Metal. Exports stream to disk with bounded memory, so a 42-minute, 5,111-item timeline exports in 13 minutes with the plastic process under 250 MB.

## Features

**Editor**
- Native window with sound, a multi-track timeline, a canvas you can drag, scale and crop on, an inspector, and a media browser
- Edit, Colour, Audio and Deliver workspaces, with select, blade, ripple, roll, slip and zoom tools
- Edits made outside the window, by the CLI, an agent or another window, merge item by item. A real conflict asks you which side wins.
- Every save is a revision you can list and undo

**Cutting**
- Jump cuts that find dead air and retakes, with a check that no cut lands mid-word
- Keyframes with 13 named curves, cubic-bezier, holds and loops, on a track or on one key
- 22 transition presets, 19 blend modes, speed and reverse
- Track mattes (video inside text or any shape), echo trails, camera shake, 3D tilt, stretch and stepped time
- Speed ramps with frame-blend or optical-flow slow motion, freeze frames and morph cuts
- Reframe to 9:16 or any aspect ratio
- Proxies for heavy footage

**Captions and speech**
- On-device transcription with whisper.cpp, in any language it detects
- Word-timed captions in 21 presets, with per-word timing you can correct
- Search the transcript, remove words from the edit, and export SRT, VTT or text
- On-device narration with captions

**Audio**
- EBU R128 loudness, normalising, voice denoise and levelling, and mains-hum removal
- Pan, EQ, de-esser, volume keyframes and ducking under speech
- Tempo and beat detection, with a timeline marker on every beat
- Dialogue and music separation
- Synthesised sound effects (whoosh, riser, hit, click, pop, ding) and music beds

**Colour**
- Sliders, wheels, curves, LUT presets, `.cube` files and adjustment layers
- Auto white balance and a fit toward a reference frame, with skin tones protected
- Waveform, RGB parade, vectorscope and histogram scopes
- Log input transforms and secondary grades limited by a qualifier or window

**Effects and motion**
- Chroma and luma keys, shape masks, blur, sharpen, denoise, lens correction, corner pin, drop shadow, stroke, glow, motion blur and deflicker
- Perspective stabilisation with rolling-shutter correction
- Point tracking, so a title, mask or face blur follows its subject
- Person cutouts with Apple Vision, so titles and captions can sit behind the speaker
- GLSL shader items with keyframed params and a second picture input, and effect presets such as grain, vignette, scanlines and halation

**Graphics**
- Text titles with entrance animations
- React/TSX motion graphics rendered in headless Chrome, with three.js, Lottie and p5. Every save is linted and sampled, so a graphic that paints nothing or depends on frame order is caught before export.
- A built-in motion kit for shapes, charts, counters and camera moves
- Screenshots of web pages, links and downloads as media, and generated stills

**Export**
- H.264, HEVC, ProRes (with alpha) and VP9/WebM at any size and frame rate
- A fast 720p preview that reuses unchanged segments from a cache
- EDL and OTIO export, Premiere `.prproj` import, and import of `project.json` + `timeline.tsx` project bundles
- Package a project and all of its media into one portable folder

**For agents**
- Every command takes `--json`. The MCP server exposes 64 tools.
- `look` renders frames and contact sheets, so an agent can see its edit
- `verify` lists what would stop or spoil an export and suggests fixes
- `source print | check | apply` gives the whole project as validated text, and `--expect-rev` refuses a stale write
- `plastic app` drives the open editor: seek, play, select, screenshot

## Install

**Download:** get Plastic.app for Apple silicon from the [latest release](https://github.com/codenameakshay/plastic-v2/releases/latest). The release notes list the setup steps.

**From source:**

```sh
brew install ffmpeg whisper-cpp node
cd tools/code-render && npm ci && cd ../..
npx playwright install chromium-headless-shell   # or set PLASTIC_CHROME to a Chrome binary
mkdir -p ~/Library/Application\ Support/plastic/models
curl -L -o ~/Library/Application\ Support/plastic/models/ggml-large-v3-turbo-q5_0.bin \
  https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo-q5_0.bin
cargo build --release -p plastic-cli -p plastic-preview
```

## Quick start

```sh
plastic new recording.mov -o talk.plastic             # start a project from a recording
plastic open talk.plastic                             # open the editor window
plastic transcribe talk.plastic --captions --preset word-pop   # word-timed captions
plastic jumpcut talk.plastic --retakes                # cut dead air and retakes
plastic look talk.plastic --range 10,14 --every 0.5 --sheet sheet.jpg -o frames/   # see a section
plastic verify talk.plastic                           # check before export
plastic render talk.plastic -o talk.mp4               # export
```

`plastic --help` lists every command, and `plastic docs` prints the full guide.

## Edit with Claude Code, Codex or Cursor

```sh
plastic doctor
plastic skills install --agent all
plastic mcp install --agent all
```

Use `--agent claude`, `codex` or `cursor` to install for one client, `--dry-run` to see the targets, and `--uninstall` to remove them. Restart the client and ask it to edit a project by name. The [skill](skills/plastic/SKILL.md) teaches it to read the timeline, make an edit, check it, and share a preview.

Run the installers from a built binary in a stable location. If you move the checkout, run them again.

## Edit from your iPhone

Plastic Remote is an iPhone app that controls Plastic on your Mac: cut, trim, grade, caption, chat, upload clips from the phone and export. Turn it on in **Settings › iPhone** and scan the code. See [the guide](docs/remote/README.md).

## Benchmarks

Measured on 28 Nov 2026 on one Mac (M5 Pro, 18 cores, 24 GB), exporting real projects at 1080p60 H.264. **Cardboard** is Cardboard 1.6.0, another video editor, run on the same projects. **plastic v1** is the 19 Nov 2026 build and **plastic v2** is the 28 Nov 2026 build.

### Export time

42-minute project with 5,111 items. Cardboard ran for 89 minutes, then failed at the audio mux and wrote no file.

![Export time for a 42-minute project](docs/benchmarks/00-export-42-min.jpg)

19-minute project, 1,207 items.

![Export time for a 19-minute project](docs/benchmarks/01-export-19-min.jpg)

33-minute project, 3,341 items.

![Export time for a 33-minute project](docs/benchmarks/02-export-33-min.jpg)

5-minute reel, 623 items.

![Export time for a 5-minute reel](docs/benchmarks/03-export-5-min-reel.jpg)

6-minute reel, 448 items.

![Export time for a 6-minute reel](docs/benchmarks/04-export-6-min-reel.jpg)

3.5-minute reel, 405 items. plastic v1 could not open it.

![Export time for a 3.5-minute reel](docs/benchmarks/05-export-3.5-min-reel.jpg)

### Export speed

![Export speed on a 19-minute project](docs/benchmarks/06-speed-19-min.jpg)

![Export speed on a 5-minute reel](docs/benchmarks/07-speed-5-min-reel.jpg)

### Memory during export

plastic's number is the peak resident memory of its own process. Cardboard's is the JavaScript heap from its own log, which leaves out its decoders and GPU memory.

![Export memory on a 6-minute reel](docs/benchmarks/08-memory-6-min-reel.jpg)

![Export memory on a 5-minute reel](docs/benchmarks/09-memory-5-min-reel.jpg)

![Export memory on a 3.5-minute reel](docs/benchmarks/10-memory-3.5-min-reel.jpg)

### Agent surface

![MCP tools available to agents](docs/benchmarks/11-mcp-tools.jpg)

![CLI commands](docs/benchmarks/12-cli-commands.jpg)

### plastic v1 vs v2

The graphics-heavy minute: v1 drew every React graphic frame by frame in Chrome. Both builds produce the same picture (SSIM 0.9990 between their exports).

![Export time for a graphics-heavy minute](docs/benchmarks/14-graphics-minute.jpg)

Playback in the editor's built-in benchmark: 10 seconds at 60 fps plus 10 seeks, medians of three runs.

![Frames shown during playback of a graphics section](docs/benchmarks/15-playback-frames.jpg)

![Time to start playback in a graphics section](docs/benchmarks/16-playback-start.jpg)

![95th-percentile seek time](docs/benchmarks/17-seek-p95.jpg)

Agent commands, medians of alternating runs.

![Time to import a 5,111-item project](docs/benchmarks/18-import-5111-items.jpg)

![Time to render 5 frames from a cold start](docs/benchmarks/19-render-5-frames.jpg)

![Automated tests](docs/benchmarks/20-tests.jpg)

![Lines of Rust](docs/benchmarks/21-lines-of-rust.jpg)

**Caveats.** Cardboard exported at its "very high" quality with its hardware encoder; plastic used its defaults, and v2 writes about 2.8× the bytes of v1 for the same range. Other jobs shared the Mac during the runs, so absolute times are slower than on an idle machine. v1 and v2 runs alternated, so both saw the same load.

## Project layout

| Path | What it is |
|---|---|
| `crates/plastic-core` | Time, the project model and file format, import, frame and audio plans, edit operations |
| `crates/plastic-media` | Every subprocess: ffprobe, decoders, audio, encoder, whisper, the graphics renderer |
| `crates/plastic-render` | The wgpu compositor, captions, export, `look` and `verify` |
| `crates/plastic-cli` | The `plastic` binary and MCP server |
| `crates/plastic-preview` | The editor window (gpui) |
| `tools/code-render` | The headless Chrome renderer for React graphics |
| `skills/plastic` | The agent skill and per-command guides |

[`docs/architecture.md`](docs/architecture.md) explains how the engine fits together.

## License

[MIT](LICENSE)

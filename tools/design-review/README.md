# Graphics review pack

Build the Plastic CLI from this checkout. If the binary is outside
`target/release` or `target/debug`, set `PLASTIC_BIN` to its path.
Install the renderer dependencies with `npm ci --no-audit --no-fund` in
`tools/code-render`. The command also needs Python 3, FFmpeg, and Chromium
headless shell 1255. Set `PLASTIC_CHROME` if that Chromium is not in the
default Playwright cache.

Choose a new or empty output directory. From the Plastic checkout, run:

```sh
tools/design-review/render-graphics.sh <out-dir>
```

Open `index.md` in that directory. It links every PNG and lists the template
or primitive plus the sample times. Each graphic has an eight-frame contact
sheet and four full-size frames at both 1920 × 1080 and 1080 × 1920.
Each portrait keyframe also has a 390 × 693 copy.
Line and area charts and both function plots also have grayscale holds.
The rank-change samples show the commit frame and the frame two ticks later.

Review the contact sheets for changes over time. Use the full-size frames to
review layout and detail. Use the 390 px portrait frames to check legibility
at phone size. A contact sheet does not establish smooth playback.

The generator in `fixture/` builds a separate Plastic project for each
canvas. The production code renderer draws each requested TSX frame in the
pinned Chromium. A disposable sample project uses those transparent PNGs
as image clips at the sampled times. Stock templates are placed by
`plastic motion new` with the recommended `-v2` IDs. Chart and example
sources go directly to the worker.
`plastic look` composites the
saved timeline, including layout slots, native text, and captions. FFmpeg
tiles the output without cropping it. The generated camera plate and
silhouette matte do not require a real recording, person detection, or an
editor window.

Motion templates, fixture charts, and caption presets use the v2 design. The index
includes an exit frame for each graphic and a second speech hold for each
caption. The renderer waits for 60 GiB of free space before sampling. If Plastic skips a graphic, the command lists the gap in the index
and exits with an error.

To render a subset, repeat `--only` with the graphic IDs. Use a fresh
directory for each comparison. Keep the checkout, binary, Chromium, FFmpeg,
and host fonts the same for byte comparisons.

```sh
python3 -B tools/design-review/test_render.py
```

The test renders six graphics in both aspects twice. It checks the file set,
image sizes, index links, and byte equality. It also checks that the native
title and lower third draw above their backings and that the caption has no
second headline behind the subject.

## Legacy render guard

Run `python3 -B tools/design-review/check-v1.py --bin target/release/plastic`
with the pinned `PLASTIC_CHROME`. It checks all 22 original caption IDs,
including the legacy `behind-subject` alias, plus omitted and unknown ID
fallbacks. It renders timed words in both aspects with a synthetic matte
for the behind-subject presets. It also checks generated source and two
fixed poses per original motion template. The code-render suite separately
checks the main-derived CodeBlock and chart component goldens.

`v1-frames.json` was captured from main at `ecd45d6d`. The standalone CLI
build sorts JSON object keys in the generated TSX. `v1-cli-sources.json`
records its exact source hashes from main at `3485aafb`. The two builds
use the same frame hashes. The guard accepts only these exact source hashes
and always checks the same pixels.

To compare a different build, give `--bin` and `--runtime` for that
checkout. Keep this guard in the current checkout. `--capture` prints the
observed hashes without modifying the goldens.

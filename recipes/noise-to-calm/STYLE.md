# Noise to calm launch: house style

Read `plastic docs editing-principles` first and lock the five lines in `work/glue.md` before cutting.

A flexible **15 to 35 s** (`26.5 s` default) three-act contrast film built natively for **9:16** (`1080x1920` hero mobile shape) and **16:9** (`1920x1080`). Act 1 tears a giant 4-word headline over a dark scrolling feed and accelerates a full-height column of loud labels (optionally rolling from frame 1) into a dead stop, followed by **0.5 s of true black and silence**. Act 2 switches style automatically via `act2: "auto"` (`"field"` at 9:16: dark glowing input field with no card or counter, scattered loud labels tipping and falling off-frame per word, sunrise light growing straight out of the field on send; `"card"` at 16:9: close-up card knocking out dimmed labels with a rising counter). Act 3 brings back the **exact same full-height column** over rising sunrise light and flips each loud label in real 3D (`rotateX`) into its calm twin — zero duplicates when the list is short, labels only (no sentences), living SVG drawings or overlapping die-cut stickers with landing wobble, and an optional drawer opening one calm label into a real portrait screen capture (`84%` width, held `1.5 s`). The ending is **at most `2.0 s`** and morphs the last calm label straight into the brand mark.

## Format & scaling for any duration `D`

| Thing | Value |
|---|---|
| Frame | `1080x1920` (9:16 default; safe area `8%..86%` width, `12%..78%` height) or `1920x1080` (16:9). |
| Frame rate | Any fps (`30` default, or `24`/`60`). Put cuts on exact `frame / fps` boundaries. |
| Length `D` | `15` to `35 s` (`26.5 s` default). Ending **always `<= 2.0 s`**. |
| Scene fractions of `D` | Act 1 `0 -> 0.272 D`, Act 2 `0.272 D -> 0.543 D` (starts with `>= 0.5 s` black silence), Act 3 `0.543 D -> 1 - endDur/D`, End `min(2.0, 0.072 D)`. |
| Export | H.264, `--size <W>x<H> --fps <FPS> --bitrate 12 --target-lufs -14 --limiter-ceiling-dbtp -1`. |

Example cuts: at `D = 26.5 s` (`30 fps`): `0 -> 7.20 -> 14.40 -> 24.60 -> 26.50`. At `D = 19.0 s` (`30 fps`): `0 -> 5.17 -> 10.33 -> 17.63 -> 19.00`.

`duration` in a CONFIG does not move the other times. When a clip is not the length its template ships with, multiply every other time in that CONFIG (`rollStart`, `rollEnd`, `deadStopAt`, `typeEnd`, `openStart`, `openEnd`, `flipStart`, `calmRollEnd`, `isolateEnd` and so on) by new length / shipped length, and keep `fadeInStart >= 0.50`.

## Type, colours, and fonts

All template defaults are video-editor example content. Replace every label, word, colour, font, and mark strictly inside `CONFIG`. Every template uses **standard `mixHex(a, b, t)`** matching `lerp`/`GLSL mix` (`t = 0` returns `a`, `t = 1` returns `b`).

- **Font stacks**: Every font CONFIG field (`fontFamily`, `chaosFont`, `calmFont`, `titleFont`, `bodyFont`, `wordmarkFont`, `taglineFont`, `monoFont`) accepts either a single family name (e.g. `"Space Grotesk"`) **or** a full CSS font stack (e.g. `"BrandSans, Inter, sans-serif"`) so pre-installed local brand fonts in `~/Library/Fonts` work without extra downloads.
- **Google Fonts fallback install**: `Archivo`, `Space Grotesk`, `Inter`, `Newsreader`, `JetBrains Mono` via `plastic fonts install`.

| Role | Colour | CONFIG key |
|---|---|---|
| Chaos canvas / headline | `#151517` / `#FAFAF7` | `chaosBg`, `ink`, `rgbLeft`, `rgbRight` |
| Act 2 void / field / card | `#000000` / `#111113` / `#FAF0DC` | `bg`, `fieldBg`, `fieldInk`, `cardBg`, `cardInk`, `mutedInk`, `glowColor` |
| Sunrise backdrop | `#FAF2E4` -> `#F7D3A6` -> `#E88D5A` | `sunriseTop`, `sunriseMid`, `sunriseHorizon`, `sunriseGlow` |
| Brand accent | `#E05A33` (example) | `accent` (all derived tints/glows/shadows compute via `mixHex`) |
| Calm ink contrast | `#241E18` (override `#FFFFFF` on dark pills) | per-item `calmInk` |
| End wash | `#FBF8EC` -> `#F8F3DA` -> `#F4E9BB` | `bgTop`, `bgMid`, `bgBottom`, `ink` |

## Pictures, logos, and stock

- **Aspect-matched stock**: Use `--aspect tall` for `9:16`, `--aspect wide` for `16:9`, `--aspect square` for `1:1`. Resize dark-strip stills to `~2x` drawn box (`360x240`) so `MotionBlur` stays fast and deterministic under 4 GB memory.
- **Logos (`end-card.tsx`)**: Pass any inline SVG path + its real `viewBox` via `markPath` and `markViewBox` (e.g. `"0 0 1024 1024"`), **or** bind a raster PNG via `assets.mark`. Note: `plastic media add` cannot generate posters for `.svg` files (ffmpeg has no SVG decoder), so rasterize SVGs to PNG (e.g. `qlmanage -t -s 512`) before adding them as media.
- **Calm stickers & real app screens (`reel-column.tsx`)**:
  - `sticker`: per-item asset key for an oversized die-cut picture/sticker (`1.08 * pillH`) positioned at label height, overlapping the pill edge with a damped landing wobble.
  - `calmMediaMode: "screenshots"`: per-item `screenshotAsset` (or shared `assets.screenshot`) cropped at `cropY`.
  - `drawer`: set `drawer: { itemIndex: 2, start: ..., openDur: 0.42, hold: 1.50, closeDur: 0.36, asset: "screen1" }` to open one calm label downward like a drawer into a real portrait screen capture (`84%` width, held `1.5 s`).

## Scene grammar

| Scene | Fraction of `D` | Templates | Editing rules used (from `plastic docs editing-principles`) |
|---|---|---|---|
| Act 1 Chaos | `0.000 -> 0.272` | `reel-column.tsx` (`mode: "chaos"`) + `glitch-headline.tsx` | Pacing, Beat sync, Camera push-in, Match cut setup, Speed ramp, One colour accent, Rhythm |
| Act 2 Turn | `0.272 -> 0.543` | `card-counter.tsx` (`act2: "auto" \| "card" \| "field"`) | Silence before reveal (`>= 0.5 s` true black), Cause then live result, Material morph, One colour accent, J-cut swell |
| Act 3 Calm Flip | `0.543 -> 1 - end/D` | `reel-column.tsx` (`mode: "calm-flip"`) | Camera scale, Label-for-label 3D match cut, Slow down to read, Same material reshaped, Sound bridge, Callback, Hold final label |
| End Card | `<= 2.0 s` | `end-card.tsx` | Build mark from screen piece, One colour accent, Sound bridge, Callback warmth, Hold |

## Motion & safety rules

- **9:16 safe area**: All pills, headline, input field, end mark, wordmark, and optional footnote stay inside `8%..86%` width (`pillW = 0.78 * W`, `left = 0.08 * W`) and `12%..78%` height (`footnote` at `bottom: 22%` when used).
- **No duplicate labels**: In `calm-flip` (and in `chaos` when `noDuplicates: true`), out-of-range indices are skipped so a short list simply ends cleanly instead of repeating.
- **Roll from frame 1**: Set `rollFromStart: true` and `initialVelocity` (e.g. `2.8`) in `chaos` mode to open mid-scroll on frame 1.
- **Leftover knockout cascade**: In `card-counter.tsx`, if `knockoutLabels.length` exceeds the number of typed words, remaining labels automatically tip/knock out between the final word and `openStart`.
- **Optical `MotionBlur`**: `samples = 1` (`shutter = 0`) at rest; `clamp(round(movePxPerFrame / 7) + 2, 4, maxSamples)` while moving. Never fake blur with CSS `filter: blur()`.
- **Real 3D flip**: `perspective(1400px) rotateX(180 * springEase(u, 11.5, 0.70))` with per-item damped sticker wobble right as each pill lands.

## Sound map

- **Act 1 (`0 -> end - 0.03 s`)**: Glitch bursts, snap ticks (or immediate roll ticks if `rollFromStart: true`), rising tension drone, velocity-synced slot ticks — hard-cut to digital zero.
- **True black silence (`>= 0.5 s`)** right between Act 1 and Act 2.
- **Act 2**: Isolated mechanical key clicks + soft falling/knockout thumps synced to every word; warm chord J-cut begins `~0.8 s` before Act 3 opens.
- **Act 3 & End**: Layered warm chord bed (`plastic music <project> calm` first, plus local 48 kHz pad + flip swishes + marimba notes on every 3D flip, resolving on the pill-to-mark morph). Export at `-14 LUFS`, `-1 dBTP`.

## Common failures checklist

- **Using `--aspect wide` for 9:16 stock**: Always match `--aspect tall` for `9:16`.
- **Hardcoded `viewBox="0 0 100 100"` clipping user logos**: Set `markViewBox` or bind a raster PNG via `assets.mark`.
- **Inverted `mixHex`**: `mixHex(a, b, t)` is now standard lerp (`0 -> a`, `1 -> b`).
- **Low contrast on dark calm pills**: Set per-item `calmInk: "#FFFFFF"` on dark sticker fills.
- **Duplicate labels on short lists**: Automatically prevented in `calm-flip`; set `noDuplicates: true` in `chaos` if needed.
- **Leaving a small card floating over Act 3**: Always let Act 2 open directly into Act 3 sunrise light (`act2: "field"` at 9:16, expanding card at 16:9).
- **Ending over `2.0 s`**: Keep `end-card.tsx` duration `<= 2.0 s` and morph the final calm label straight into the mark.

# Shape cuts launch film: house style

Read `plastic docs editing-principles` first and lock the five lines in `work/glue.md` before cutting.

A 25.8 s silent-voice product launch film ruled by one recurring geometric shape (`CONFIG.shape`: `'circle'` by default, with `'triangle'` and `'line'` as working alternatives). It opens on a quiet backlit rim of that shape in the dark, bursts into 35 rapid photographic match-cuts (0.20 to 1.04 s) where every picture holds one centered object at the exact same spot and size (within 1% of the frame), pauses mid-film on a dark cellular breather that narrows to one glowing shape, accelerates through single-word beat swaps, and stops hard on near-black over a thin lit horizon callback where the sentence assembles word by word and the trailing period dot becomes the accent dot of the wordmark.

## Format

| Thing | Value |
|---|---|
| Default frame | `1920x1080` (16:9), `25 fps`, `645 frames` (`25.800 s`). |
| Vertical delivery | Every template adapts automatically to `1080x1920` (9:16), keeping text readable at phone size inside safe margins. |
| Shape lock | `targetCx = 0.50`, `targetCy = 0.435` (16:9) / `0.46` (9:16), `targetRadius = 0.305 * min(W, H)` (16:9) / `0.342 * min(W, H)` (9:16). Measured center and radius stay within `<= 1%` of the frame across every cut. |
| Timeline layout | One video track (`Scenes`) with 38 edge-to-edge `<code>` items on exact 25 fps frame boundaries (`frame / 25`, e.g. `0`, `1.24`, `2.28`, ...). One code graphic active per frame, zero overlaps. |
| Export | H.264, `--fps 25 --bitrate 12 --target-lufs -14 --limiter-ceiling-dbtp -1`, stereo 48 kHz. |

## Type and colour

| Role | Font | Weight | Size (% of `min(W, H)`) | Colour |
|---|---|---|---|---|
| Arc phrases (Act 2 & Act 4 lead) | `EB Garamond` | `500` | `8.5%` (16:9) / `9.5%` (9:16), fixed `4% H` below circle edge | `#1B1917` on light grounds, `#ECEAE2` on dark grounds |
| Beat-swap words (`textScale: 1.20`) | `EB Garamond` | `500` | `10.2%` (16:9) / `11.4%` (9:16), same fixed arc below circle | `#1B1917` on light grounds, `#ECEAE2` on dark grounds |
| Outro assembled sentence | `EB Garamond` | `500` | `8.2%` (16:9) / `7.4%` (9:16), auto-shrunk if >31 chars | `#ECEAE2` on `#0B0C0E` |
| Closing wordmark | `EB Garamond` | `500` | `20.5%` (16:9 & 9:16), auto-shrunk for long names | `#ECEAE2`, with the landed dot in `CONFIG.accent` |
| Wordmark subtitle | `EB Garamond` | `400` | `4.8%` (16:9) / `5.0%` (9:16) | `color-mix(in srgb, #ECEAE2 88%, #0B0C0E)` |

Install the font before rendering:
```sh
plastic fonts install "EB Garamond" --styles 400,500,600,400italic
```

| Token | Value | Job |
|---|---|---|
| Opening black | `#050507` | Backlit shape rim and distant star |
| Outro near-black | `#0B0C0E` | Hard stop backdrop behind the thin lit horizon |
| Horizon glow | `#9AB5C8` core / `#4C6273` halo | Curved planetary horizon callback at `y = 0.805 H` (center) to `0.915 H` (edges) |
| Editorial inks | `#ECEAE2` (light), `#1B1917` (dark) | Warm print off-white and deep charcoal; flip per shot for instant contrast |
| Hero accent | `CONFIG.accent` (default `#2F6BFF`) | Used ONLY on the final dot that becomes part of the wordmark (with a crisp `color-mix` highlight and glow so it reads clearly on `#0B0C0E`). Every other frame stays photographic or monochrome so the final dot owns the eye. |

## Pictures: stock only & how to measure `focusX`, `focusY`, `radius`

Use real Pexels stock photos or video clips only via `plastic stock` (at least 20 distinct subjects; 36 for the full 25.8 s cut: 35 shape cuts plus 1 macro breather). Never use AI-generated images or video, never repeat a clip in the same video, and inspect every pick at full size to reject brand logos, watermarks, or distracting text. Alternate bold flat light grounds (taupe, cream, pale grey, pastel blue, parchment) with deep dark grounds (black, burgundy, navy, charcoal) so the cuts snap with high contrast. Save every credit line to `work/credits.txt`.

### Measuring `focusX`, `focusY`, and `radius` per picture

`shape-cut.tsx` and `breather-focus.tsx` include an `alignSubjectToTarget(imgW, imgH, focusX, focusY, radius, cx, cy, targetR)` helper that scales and translates each picture without stretching so the subject lands within `<= 1%` of the frame's locked center and radius:

1. **Measure the subject bounding box** `[x0, y0, x1, y1]` in the source image's natural pixel dimensions `(imgW, imgH)` (ignore background shadows or stems; measure the core circular, triangular, or horizontal body):
   - For `'circle'`: `focusX = ((x0 + x1) / 2) / imgW`, `focusY = ((y0 + y1) / 2) / imgH`, `radius = ((x1 - x0 + y1 - y0) / 4) / imgH`.
   - For `'triangle'`: `radius = ((y1 - y0) / 1.68) / imgH`, `focusX = apex_x / imgW`, `focusY = y0 / imgH + 1.12 * radius`.
   - For `'line'`: `focusX = 0.50`, `focusY = horizon_y / imgH`, `radius = 0.30` (adjust `radius` to zoom the line cleanly to fill width).
2. **Sample the ground colour** (`CONFIG.ground`): take the median RGB of the four image corners (or a clean patch near the edge). If scaling a tightly framed photo leaves narrow margins outside its edge, `shape-cut.tsx` feathers the image smoothly into `CONFIG.ground` so no hard border ever appears.
3. **Verify with a contact sheet**: after setting `focusX`, `focusY`, and `radius` in each shot's `CONFIG`, render one mid-frame per shot with `plastic look` and overlay a single reference circle at `(0.50 W, 0.435 H)` with radius `R = 0.305 * min(W, H)`. For `'triangle'`, overlay the triangle with its tip at `(0.50 W, 0.435 H - 1.12 R)` and its base from `0.50 W - 0.97 R` to `0.50 W + 0.97 R` at `0.435 H + 0.56 R`. Triangle and line films set their words on a straight line, not on an arc. Adjust any shot whose center or radius drifts by more than `1%` (`~11 px` on 1080p) before exporting.

## Scene grammar (fractions of D = 25.80 s)

`structure.json` stores these exact boundaries as data. Cut on exact 25 fps frame numbers (`f / 25`).

| Act / Shots | From | To | Dur (s) | What happens | Template | Editing rules used |
|---|---|---|---|---|---|---|
| Act 1: S00 | `0.0000` | `0.0481` | `1.24` (31f) | Quiet opening on `#050507`: backlit top rim of the shape breathing slowly upward with a distant star and 35mm grain | `opening-rim.tsx` | 6 (slow open), 12 (frames ending) |
| Act 1: S01–S09 | `0.0481` | `0.2496` | `5.20` (9 shots: `1.04, 1.04, 0.44, 0.24, 0.24, 0.52, 0.60, 0.52, 0.56 s`) | Text-free match-cuts locking the shape across bold light and dark macros; two slow 1.04 s cuts establish the rule before accelerating | `shape-cut.tsx` | 2 (beat sync), 4 (subtle push), 5 (shape match-cut), 6 (speed ramp), 10 (one beat) |
| Act 2: S10–S13 | `0.2496` | `0.3380` | `2.28` (4 shots: `0.60, 0.52, 0.56, 0.60 s`) | Plain statement part 1 sits pinned on a fixed arc `4% H` outside the circle in dark ink `#1B1917` across 4 light-ground cuts | `shape-cut.tsx` | 2 (beat sync), 5 (shape lock + pin line), 10 (one beat) |
| Act 2: S14–S18 | `0.3380` | `0.4140` | `1.96` (5 shots: `0.32, 0.40, 0.32, 0.44, 0.48 s`) | Plain statement part 2 swaps cleanly on the beat and stays pinned on the same arc across 5 cuts, flipping light/dark ink per ground | `shape-cut.tsx` | 2 (beat sync), 5 (shape lock + pin line), 10 (one beat) |
| Act 2: S19–S22 | `0.4140` | `0.4667` | `1.36` (4 shots: `0.32, 0.40, 0.32, 0.32 s`) | Plain statement part 3 holds under 4 tight cuts building tension toward the mid-film reset | `shape-cut.tsx` | 2 (beat sync), 5 (shape lock + pin line), 10 (one beat) |
| Act 3: S23 | `0.4667` | `0.5457` | `2.04` (51f) | Cellular/bubble macro breather: previous line fades out (0–0.48 s) from the exact same arc position, soft dark iris narrows while pushing in 14% until one single shape glows alone in the dark | `breather-focus.tsx` | 4 (push-in), 6 (slow breather), 9 (sound dip), 11 (riser bridge) |
| Act 4: S24–S27 | `0.5457` | `0.5907` | `1.16` (4 shots: `0.28, 0.24, 0.32, 0.32 s`) | Snaps back to fast rhythm with the turn line pinned outside the circle | `shape-cut.tsx` | 2 (beat sync), 5 (shape lock + pin line), 6 (fast cuts), 10 (one beat) |
| Act 4: S28–S36 | `0.5907` | `0.6853` | `2.44` (9 shots: `0.28, 0.32, 0.24, 0.28, 0.28, 0.28, 0.24, 0.20, 0.32 s`) | Three rapid larger-type promise beat swaps (`textScale: 1.20`, 3 shots each) on the same fixed arc, accelerating to the climax dark circle | `shape-cut.tsx` | 2 (beat sync), 5 (shape lock + swap words), 6 (fastest run), 10 (one beat) |
| Act 5: S37 | `0.6853` | `1.0000` | `8.12` (203f) | Hard stop to `#0B0C0E` + thin glowing bottom horizon; tail phrase straightens & glides up-right (`0–0.24 s`, `MotionBlur`); leading words pop in every `0.40 s` (`0.44, 0.84, 1.24, 1.64 s`); `1.72 s` reading hold; period dot detaches (`3.36 s`) and arcs (`MotionBlur`) into the `CONFIG.accent` dot of the centered wordmark (`3.64 s`) + subtitle (`3.76 s`), holding cleanly to `25.80 s` | `horizon-wordmark.tsx` | 2 (beat pops), 5 (carry tail phrase), 7 (build logo from period dot), 8 (one accent color), 9 (pull-back before reveal), 11 (chord swell), 12 (horizon callback), 13 (reading + logo holds) |

## Motion rules

- **Hard cuts only**: Zero crossfades between photographic shots. Every cut lands on an exact 25 fps frame boundary (`frame / 25`).
- **Alive stills within 1% lock**: Give every still shot in `shape-cut.tsx` a subtle `motion: 'push' | 'pull' | 'drift-cw' | 'drift-ccw'` with `motionAmount: 0.020–0.026` anchored strictly at `(focusX, focusY)` with `ease-out` (`1 - (1 - u)^2.4`). That keeps every shot organically alive while shifting radius by at most `~0.6%` of frame height.
- **Film finish on every frame**: Apply `vignette: 0.38–0.50` and frame-keyed animated `grain: 0.14–0.22` across every shot (including the dark opening and outro) so stills never look clinical and 8-bit horizon gradients never band.
- **MotionBlur only on fast moves**: Wrap ONLY the 6-frame `tailPhrase` glide (`0.00–0.24 s`) and the 7-frame detached dot flight (`3.36–3.64 s`) inside `MotionBlur` (`fps={25}`, `shutter={180}`, `samples={12}`). Keep slow pushes and holds sharp (`samples = 1`).
- **Any-brand dot landing**: `horizon-wordmark.tsx` automatically detects the first lowercase `i` or `j` in `CONFIG.wordmark`, swaps it for a dotless `ı`/`ȷ`, and locks the landed accent dot mathematically centered above that stem via an inline relative wrapper. If a brand name has no `i` or `j` (e.g. `Lux`), the dot lands cleanly as an accent period right after the name. Long names (14+ letters) auto-scale inside safe margins in both 16:9 and 9:16.

## Sound map (no voice)

Stereo 48 kHz, exported with `--target-lufs -14 --limiter-ceiling-dbtp -1`. Give each sound one job:

1. **Minimalist pulse bed (`0.00–25.80 s`)**: Build the bed with `plastic music` first (e.g. `plastic music <project> calm --bpm 150` layered with clean 48 kHz WAV synthesis so it evolves cleanly) — or use `plastic stock "minimal ambient pulse" --audio --category music` as an alternative if not rate-limited. Keep a quiet dark ambient shimmer during `0.00–1.24 s`, opening into a steady warm 150 BPM (`0.40 s` beat) minimalist electronic/acoustic pulse from `1.24 s`; low-pass filter dip during the `12.04–14.08 s` bubble breather; full drive through `14.08–17.68 s`; sudden pull-back to airy low pad at `17.68 s` (horizon hard stop); warm resolving harmonic swell at `21.32 s` (wordmark reveal), fading smoothly from `23.5 s` to silence at `25.80 s`.
2. **Tactile cut tick (every hard cut `1.24–17.36 s`)**: One crisp, short dry percussive tick/click (`~25–40 ms`, subtle alternating L/R pan `+-0.18`) locked to every picture cut so the eye and ear feel every shape lock together.
3. **Breather sweep (`12.04–14.08 s`)**: Subtle filtered downward whoosh into the bubble breather and a soft rising shimmer leading back into the `14.08 s` cut.
4. **Horizon stop & word pops (`17.68–19.32 s`)**: One deep muted sub-thump on the `17.68 s` hard stop, followed by four soft crisp key ticks at `18.12, 18.52, 18.92, 19.32 s` as each leading word pops into the sentence.
5. **Dot-to-wordmark chime (`21.32 s`)**: One warm, resonant bell/chord bloom right as the dot lands and turns `CONFIG.accent`.

## Templates

Copy templates from `<project>/recipe/templates/` into `work/`, edit only `CONFIG`, and verify with `plastic code check <file> --width <W> --height <H> --fps 25 --duration <D> --sheet <png>` before placing. Always pass mid-frame times `(frame + 0.5) / 25` to `plastic look --at`.

| Template | Role | Key `CONFIG` fields | Assets |
|---|---|---|---|
| `opening-rim.tsx` | S00 backlit opening rim | `shape`, `bg`, `accent`, `rimColor`, `rimHalo`, `sparkColor`, `targetCx`, `targetCy`, `targetRadius`, `showStar`, `grain`, `duration` | none |
| `shape-cut.tsx` | S01–S22 & S24–S36 aligned photographic match-cuts | `shape`, `focusX`, `focusY`, `radius`, `targetCx`, `targetCy`, `targetRadius`, `ground`, `grade`, `vignette`, `grain`, `motion`, `motionAmount`, `text`, `textColor`, `textScale`, `fontFamily`, `duration` | `media` (stock photo or video) |
| `breather-focus.tsx` | S23 mid-film cellular iris breather | `shape`, `focusX`, `focusY`, `radius`, `targetCx`, `targetCy`, `targetRadius`, `ground`, `grade`, `grain`, `exitText`, `exitTextColor`, `exitTextFadeEnd`, `irisStart`, `irisEnd`, `duration` | `media` (macro bubbles/cells photo or video) |
| `horizon-wordmark.tsx` | S37 horizon callback, word assembly, dot-to-wordmark reveal | `shape`, `bg`, `horizonCore`, `horizonHalo`, `textColor`, `accent`, `leadWords`, `tailPhrase`, `glideDuration`, `leadTimes`, `dotDetachAt`, `wordmarkAt`, `subtitleAt`, `wordmark`, `dotLetterIndex`, `subtitle`, `grain`, `duration` | none |

## Checklist of common failures

- **Drifting circle center or size (> 1%)**: Guessing `focusX`/`focusY`/`radius` by eye causes the circle to jump left/right or pulse in size across cuts. Always measure pixel bounding boxes and verify with a guide-circle sheet.
- **Hard rectangular edges on scaled photos**: When a subject occupies >60% of its source photo height, scaling it down to `targetRadius` exposes the canvas outside the photo. Always sample the photo's corner color into `CONFIG.ground` so `shape-cut.tsx`'s radial feather blends seamlessly.
- **Unreadable or overlapping arc text**: Keep the arc strictly outside the circle (`~4% H` below the bottom edge) at one fixed vertical baseline across all shots (`shape-cut.tsx` and `breather-focus.tsx`), measure each subject's outer edge so petals or rims never spill below `targetRadius`, and flip `textColor` between `#1B1917` (light grounds) and `#ECEAE2` (dark grounds).
- **Weak non-circular subjects**: Reject angled ellipses (tilted pads or plates), cropped edges (water rings cut at the top), irregular piles, or cluttered backgrounds (fences, stems). Every subject must read as a clean full circle at a glance and fill the locked guide.
- **Third-party logos or repeated stock**: Camera lenses, watches, vinyl labels, and coins often carry brand names. Inspect every photo at full size before adding it, and never reuse the same asset twice.
- **Clipped horizon or rim glow**: SVG `<filter>` defaults to tight `objectBoundingBox` padding and slices wide Gaussian blurs in a straight horizontal line. Always keep `filterUnits="userSpaceOnUse"` spanning beyond the frame on `horWideBlur`, `horTightBlur`, `softGlow`, and `tightGlow`.
- **Static stills or banded horizons**: Never set `grain: 0` on the dark opening or outro horizon (8-bit H.264 will band), and keep subtle `motion` active on every still shot.
- **Wrong `plastic look` timestamps or fps**: Always pass mid-frame times `(frame + 0.5) / 25` to `plastic look --at` and `--fps 25` to `plastic verify` and `plastic export`.

# Status Morph: House Style

Read `plastic docs editing-principles` first and lock the five lines in `work/glue.md` before building.

An assistant-at-work reel of any length (6 s to 30+ s; `25.4 s` default demo at `120 BPM`) in `1:1` (`1080x1080`), `9:16` (`1080x1920`), or `16:9` (`1920x1080`), told through **one ray-marched, glossy, wet, pillowed 3D signed-distance-field object that never leaves pure black**. Every built-in icon separates `solids` (boolean union) and `holes` (subtracted) so overlapping subpaths never punch accidental holes; custom `CONFIG.markPath` accepts any `markViewBox` and `evenodd` holes. Each field is rasterised at `512x512` using the real distance to the outline into a 32-bit `FloatType` RGBA `DataTexture` (`NearestFilter` with manual 4-tap bilinear interpolation in GLSL). One fullscreen GLSL ray-march shader renders **both** holds and changes — zero jump at `w = 0` and `w = 1`, zero bevel ridges, zero inner ball, zero bow-tie or petal artifacts, and organic melting across holes and multi-part icons.

## Format

| Thing | Value |
|---|---|
| Frame | `<W>x<H>` — `1080x1080` (`1:1`, default), `1080x1920` (`9:16`: icon `52%` of width centered at `0.365 H`, pill top `0.512 H`, text `7.8%` of width, 1-line pill `16.0% W` tall, 2-line pill `24.0% W` tall, max pill width `72%` centered = `14%–86%` W, group centered around `43% H`, all inside phone safe zones `8%–86%` W and `12%–78%` H, soft halo `1.18 W × 0.58 H`), or `1920x1080` (`16:9`). |
| Frame rate & length | `<FPS>` (default `30 fps`), any `CONFIG.duration` (`25.4 s` = `762 frames` default, 13 beats at 120 BPM; endings `<= 2 s`). |
| Export | H.264, `--size <W>x<H> --fps <FPS> --bitrate 12 --target-lufs -14 --limiter-ceiling-dbtp -1`. |

## Type and colour

Everything sits on pure `#000000`. Color comes only from the active wet 3D SDF object, its soft surrounding halo, and the top-edge bounce light across the dark frosted-glass pill. Shadow rolloff is lifted so blues read bright icy sky/cobalt, never dark navy or violet.

| Role | Colour | Where it goes |
|---|---|---|
| Stage canvas | `#000000` | Full-frame background |
| Pill interior | `#14161B` to `#0E1015` | Frosted capsule behind bottom edge of icon |
| Pill top rim & inner glow | Active icon's bottom colors (`glowBL`, `glowBR`) | Top specular border and upper inner spotlight |
| Pill text | `#F5F8FC` | Crisp high-contrast off-white status label (`\n` supported for two lines; never shrinks below `5%` of width) |
| Brand mark & fallback palette | `CONFIG.accent` / `CONFIG.markColors` | Set `CONFIG.singleAccentMode = true` to derive every icon's 4-corner gradient from one brand hex |

| Role | Font (`CONFIG.fontFamily`) | Weight | Size |
|---|---|---|---|
| Status pill label | `Outfit` (`Plus Jakarta Sans` fallback) | `300` (width estimator scales for heavier weights via `1 + max(0, fontWeight - 300) * 0.00032`) | `1:1`: `6.7%` of `unit` (`16:9`: `6.5%`), `9:16`: `7.8%` of width (max width `72%` centered = `14%–86%`; `\n` gives two lines at the same size; auto-shrink floor `5%` of width) |

Install Google Fonts before rendering:
```sh
plastic fonts install "Outfit" --styles 300,400,500
plastic fonts install "Plus Jakarta Sans" --styles 400,500
```
See `plastic docs fonts` for font options. Any font installed in `~/Library/Fonts` can also be named in `CONFIG.fontFamily`; bundled local `@font-face` files inside the project folder are not loaded by code-render.

## Built-in icon library (28 own-drawn icons + custom `mark`)

Select by name in each `CONFIG.beats` entry:
`mark` (renders `CONFIG.markPath` inside any `CONFIG.markViewBox`, e.g. `100` or `"0 0 1024 512"`, with optional `CONFIG.markScale` and `CONFIG.markDilate`), `scissors`, `waveform`, `captions`, `palette`, `clock`, `play`, `camera`, `chat`, `microphone`, `receipt`, `plate` (plate and fork), `coffee`, `taxi`, `plane`, `house`, `bed`, `ticket`, `cart`, `coin`, `people`, `handshake`, `check`, `calendar`, `bolt`, `wine` (wine glass), `scales`, `gift`, `pizza` (pizza slice).

Common aliases (`plate-and-fork`, `mic`, `subtitles`, `color`, `colour`, `lightning`, `checkmark`, `shopping`, `flight`, `car`, `cab`, `wine-glass`, `wine glass`, `balance`, `justice`, `present`, `pizza-slice`, `pizza slice`) resolve cleanly.

Multi-part built-in icons (`scissors`, `clock`, `camera`, `microphone`, `taxi`, `bed`, `cart`, `people`, `calendar`, `wine`, `scales`, `gift`) union their `solids` before subtracting `holes` so overlapping strokes never punch accidental holes (`taxi` wheels sit cleanly inside chassis at `y = 77`). `coin` uses `evenodd` for concentric rings.

Each beat also accepts optional per-beat fields:
- `text`: use `"\n"` for a two-line pill label at the same font size (pill height springs smoothly between `oneLineH` and `twoLineH`).
- `morphDuration`: override `CONFIG.morphDuration` for that beat's transition.
- `gentle: true`: arrive smoothly without the `180°` half turn or horizontal mirror (`rotY` peak `0.14 rad`, `scalePop` floor `0.95`).

## Scene grammar (fractions of total length D; default D = 25.40 s)

Built as **one continuous Three.js code graphic** (`status-morph.tsx`) so the SDF shader never cuts or switches pipelines across beats.

| # | Phase (job) | From | To | Default (s) | Example icon & status | What happens | Editing principles used |
|---|---|---|---|---|---|---|---|
| 0 | Hook & open | `0.000` | `0.102` | `2.60` | `mark` — `"Let's cut"` | With `hasIntro: true`, opens directly on the glowing mark, glides through a tilted slice (`0.25–0.88 s`, `rotY` peak `0.94 rad`, `scalePop` floor `0.86`) into the full icon as the pill opens. With `hasIntro: false`, beat 0's label stands crisp on frame `0`. | Beat sync, Keep material, First frame sets callback |
| 1 | Step 1 | `0.102` | `0.181` | `2.00` | `camera` — `"Finding the best take"` | SDF blend (`0.64 s` default, or `beat.morphDuration`) with tilted `180°` turn (or `gentle: true`), moving lopsided drop smooth-union, pill width & height spring, text wipes L→R | Pacing, Beat sync, Match position, Carry motion, Sound moves with object |
| 2 | Step 2 | `0.181` | `0.260` | `2.00` | `scissors` — `"Cutting the silence"` | SDF blend into bright icy sky-blue scissors | Pacing, Beat sync, Match position, Keep material, Lead with one colour |
| 3 | Step 3 | `0.260` | `0.339` | `2.00` | `waveform` — `"Matching the music"` | SDF blend into emerald-gold waveform bars | Pacing, Beat sync, Match position, Keep material, Rhythm |
| 4 | Step 4 | `0.339` | `0.417` | `2.00` | `captions` — `"Adding captions"` | SDF blend into spectral subtitle card | Pacing, Beat sync, Match position, Keep material, Rhythm |
| 5 | Mid rest | `0.417` | `0.457` | `1.00` | `mark` — `"Done!"` | Brief hush before reveal, warm chord, opening mark returns on compact capsule | Match position, Silence before reveal, Callback to mark, Hold the big word |
| 6 | Step 5 | `0.457` | `0.535` | `2.00` | `palette` — `"Fixing the colour"` | SDF blend into violet-amber palette | Pacing, Beat sync, Match position, Keep material, Rhythm |
| 7 | Step 6 | `0.535` | `0.614` | `2.00` | `bolt` — `"Smoothing the cuts"` | SDF blend into gold-emerald lightning bolt | Pacing, Beat sync, Match position, Keep material, Rhythm |
| 8 | Step 7 | `0.614` | `0.693` | `2.00` | `microphone` — `"Cleaning the voice"` | SDF blend into mint-sky microphone | Pacing, Beat sync, Match position, Keep material, Rhythm |
| 9 | Step 8 | `0.693` | `0.772` | `2.00` | `clock` — `"Tightening the pace"` | SDF blend into luminous cobalt clock face | Pacing, Beat sync, Match position, Keep material, Rhythm |
| 10 | Step 9 | `0.772` | `0.850` | `2.00` | `play` — `"Checking the render"` | SDF blend into coral-violet play triangle | Pacing, Beat sync, Match position, Keep material, Rhythm |
| 11 | Step 10 | `0.850` | `0.929` | `2.00` | `check` — `"Ready to post"` | SDF blend into emerald-cyan checkmark | Pacing, Beat sync, Match position, Keep material, Rhythm |
| 12 | Closing rest | `0.929` | `1.000` | `1.80` | `mark` — `"Done!"` | With `hasOutro: true`, text fades first (`outroPillFadeAt .. +0.13 s`), then pill shrinks/fades (`outroShrinkAt .. +0.28 s`). With `loopWipeAt` set (and `hasOutro: false`, `hasIntro: false`), the last label wipes into beat 0's label over `loopWipeDur` (`0.42 s` default) while icon rest scale, palette, bob, and glow converge to frame `0`. | Match position, Silence before reveal, Callback to opening mark, Hold the big word |

## Motion & SDF rules (with numbers)

- **Exact 2D signed distance field (`sdfSize = 512`, `FloatType`).** Built-in icons union `solids` and subtract `holes`; `CONFIG.markPath` uses `evenodd` with any `markViewBox` (`100` or `"minX minY w h"`), optional `markScale` (default `1.0`), and optional `markDilate` (default `0.0`). Distances are computed to the real outline pieces in a 32-bit `FloatType` RGBA `DataTexture` (`NearestFilter` + manual 4-tap bilinear sampling in GLSL `sampleSdf`), eliminating stairsteps and bevel ridges.
- **Single ray-marched pillowed SDF (`morphDuration = 0.64 s`, `48` max steps, `0.0014` hit threshold, `0.72` step safety factor).**
  - Normal finite-difference step matches texel size: `eStep = 2.0 * (2.0 / uSdfSize)` (`0.0078125` at `512`).
  - Smooth dome inflation (`halfThick = 0.16`, `rBevel = 0.105`, `tDome = clamp(-d2 / 0.30, 0.0, 1.0)`, `dome = 0.072 * (1.0 - pow(1.0 - tDome, 1.6))`).
  - Blend: `dBlend = mix(dA, dB, wLocal)` with slow spatial noise lag (`sin/cos * 0.36 * sin(u * PI)`).
  - Smooth union (`smin`, `k = 0.32`) with a lopsided moving drop (`dropR = 0.35 + asym`) in the middle third (`smoothstep(0, 0.36, dropAmt)`), plus `-0.036 * dropAmt` plumpness.
  - Turn: `rotY = ±easeInOutSine(u) * PI` (with `pB.x = -p.x` so landing is exact un-mirrored identity), tilted by `rotX = 0.34 * sin(u * PI)` and `rotZ = ±0.38 * sin(u * PI)`, with `+14%` horizontal stretch. When `beat.gentle` is `true`, `uMirrorB = 0`, `rotY` peaks at `0.14 rad`, `rotX` at `0.06`, `rotZ` at `0.05`, `scalePop` dips to `0.95`, and stretch is `+5% / -3%`.
  - Zero-jump boundary guarantee: hold breathing wobble and `uSheenX` smoothly ramp from `0` after landing and back to `0` before the next morph or `loopWipeAt`.
- **Two-line pills & minimum size.** `"\n"` splits a label onto two lines (`lineHeight: 1.12`) at the same font size; `estimateTextWidth` measures the widest line. `pillHeight` springs between `oneLineH` and `twoLineH` (`freq = 9.8`, `damp = 0.62`, or `10.2 / 0.68` during `loopWipe`). Font auto-shrink never drops below `5%` of frame width.
- **Outro & seamless loop.** Either use `hasOutro: true` (`outroPillFadeAt`, then `outroShrinkAt >= outroPillFadeAt + 0.12`), OR set `hasIntro: false`, `hasOutro: false`, and `loopWipeAt` (with `loopWipeDur: 0.42` default) so the last beat wipes back into beat 0's text, height, width, rest scale, palette, and periodic bob/glow phase (best when the last beat uses the same icon as beat 0).
- **Bright wet blown-glass light model.** Lifted diffuse curve (`pow(base, 0.84)` mix), moving broad white sheen (`uSheenX`), crisp bevel specular streaks, bright thin Fresnel rim, and traveling per-point colors.
- **Responsive framing.** `1:1`: icon `34%` centered `0.402 H`, pill top `0.538 H`, 1-line `20%` / 2-line `28%`, text `6.7%`, max pill `86%`. `9:16`: icon `52%` of width centered `0.365 H`, pill top `0.512 H`, 1-line `16.0% W` / 2-line `24.0% W`, text `7.8% W`, `sidePad = 5.5% W`, max pill `72% W` (`14%–86%` centered), halo `1.18 W × 0.58 H` with `extraGlowWide` capped at `1.18`.

## Sound map

No voiceover. Minimal tactile sound design synced to the beat grid (`120 BPM` default):
- **Soft low pulse bed (`0.00–D`)**: Warm sub heart-thump on every beat (accented every `2.0 s`), faint dark ambient pad, soft closed-hat tick on off-beats. Dips to near-silence `0.45 s` before resting beats.
- **Intro bloom (`introPillAt`, when `hasIntro: true`)**: Gentle 3-note ascending airy shimmer when the opening pill opens.
- **Per-change morph pair**: One crisp blown-glass harmonic tick + one velvety band-passed stereo air whoosh peaking at the wet-drop midpoint.
- **Warm `"Done!"` chords**: Soft resolving Fmaj9 chord on mid and closing rests (`<= 2 s` ring-out).
- **Audio `<audio volume={...}>` note**: In Plastic `timeline.tsx`, `volume` is an integer percentage `u16` (`0`–`100`, e.g. `volume={85}`), **never** a float (`1.0`).
- **Master**: Export with `--target-lufs -14 --limiter-ceiling-dbtp -1`.

## Template

Copy `<project>/recipe/templates/status-morph.tsx` into `work/status-morph.tsx`, edit **only** the `CONFIG` object at the top, and verify with:
```sh
plastic code check work/status-morph.tsx --width <W> --height <H> --duration <D> --fps <FPS> \
  --at <opening-slice,beat-midpoints,morph-midpoints,outro-or-loop> --sheet work/check.jpg
```
Test `1080x1920` (9:16) before exporting vertical reels.

## Common failures checklist

- **Jump or pop at morph boundaries or loop seam**: Keep the single SDF ray-marcher and `holdEnv` ramp active; when using `loopWipeAt`, set `hasIntro: false`, `hasOutro: false`, and return to beat 0's icon on the last beat.
- **Ridges or contour lines on bevels/flat faces**: Keep `sdfSize: 512`, `FloatType` + real outline distance SDF + manual bilinear `sampleSdf`, `eStep = 2.0 * (2.0 / uSdfSize)`, and the smooth dome curve.
- **Accidental holes in multi-part icons**: Keep built-in icons split into `solids` (union) and `holes` (subtract). Reserve `evenodd` for user `CONFIG.markPath` and `coin`.
- **Thin/wide custom mark collapses during intro**: Use `CONFIG.markScale` and `CONFIG.markDilate` (`0.015–0.025`), and keep `rotY` peak at `0.94 rad` and `extraGlowWide <= 1.18`.
- **Long label crowds or shrinks too far at 9:16**: Add `"\n"` to wrap onto two lines at the full `7.8%` size (minimum auto-shrink floor is `5%` of width).
- **Words clipped at outro or hidden by Reels UI**: Keep `outroShrinkAt >= outroPillFadeAt + 0.12`, and keep `maxPillW = 0.72 * width` at `9:16`.
- **Silent or tiny audio in `timeline.tsx`**: Pass integer percent `volume={100}`, not `volume={1.0}`.

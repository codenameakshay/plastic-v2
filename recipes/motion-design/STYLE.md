# Motion design reel: house style

A 16:9 kinetic motion-design reel (15.0 s, 60 fps, 900 frames) built from nine geometric and typographic scenes under one persistent corner HUD. Every cut carries one physical shape, colour or motion into the next scene, and every move lands on a 160 BPM beat. For the underlying pacing, beat-sync, match-cut and sound rules, run `plastic docs editing-principles`.

## Format

| Thing | Value |
|---|---|
| Frame | 1920x1080 (16:9), 60 fps, exact frame count `D x 60` (900 frames for 15.0 s). Templates also work at 1080x1920 (9:16) and 1080x1080 (1:1). |
| Length | 15.0 s default (`D`), nine scenes plus a full-length corner HUD track. |
| Export | H.264, `--size 1920x1080 --fps 60 --bitrate 12 --target-lufs -14 --limiter-ceiling-dbtp -1`. Frame count = `D x 60` (900 frames for 15.0 s). |

## Type and colour

Six high-contrast editorial colours lead the eye across dark and light fields:

| Role | Hex | Where it goes |
|---|---|---|
| Off-black | `#0e0d10` | Dark backdrops (01, 05, 06, beat 6), display ink, toggle card |
| Warm paper | `#efe9dd` | Light backdrops (03, 07, 09, beats 1 and 8), light ink, toggle knob, cube top |
| Vermilion red | `#fe4a1d` | Hero accent: ball, 02 backdrop, morph shape, toggle ON, render card, year accent |
| Royal blue | `#1b35f5` | 04 cube backdrop, ribbon 2, chart card, beats 5 and 7, morph ghost shadow 1 |
| Sun yellow | `#ffc928` | Morph ghost shadow 2, ribbon 3, highlight bar, beat 2 backdrop, hidden cube faces |
| Soft pink | `#feaec9` | Cube right face, ribbon 1 inner stripe, ease card, beat 3 eye backdrop |

| Role | Google Font | Bundled fallback | Weight / style | Size (% of H) |
|---|---|---|---|---|
| Hero display | `Archivo Black` | `Inter` (900) | 400 / 900 heavy grotesque | 28–41% H (`MAKE IT MOVE.`, `MOTION REEL`) |
| Italic accent | `Playfair Display` | `Georgia` | 700 italic | 30% H (`'26`) |
| Corner HUD & UI mono | `JetBrains Mono` | `Plastic Editorial Mono` | 500–700, uppercase, `+0.08em` tracking | 1.5–1.7% H (17–18 px at 1080p) |

Install the Google Fonts before rendering:
`plastic fonts install "Archivo Black" --styles 400`,
`plastic fonts install "Playfair Display" --styles 400italic,500italic,700italic`,
`plastic fonts install "JetBrains Mono" --styles 400,500,700`.

## Scene grammar (fractions of D)

`structure.json` holds the same scenes and event timings as data. Keep the corner HUD (`hud-overlay.tsx`) on the top video track from `0` to `1.0 D` so the section number, name and 60 fps timecode flip contrast automatically on every cut.

| # | Scene | From | To | What happens and how it joins | Template / Motion ID | Editing principles used |
|---|---|---|---|---|---|---|
| 1 | `01 TIMING` | 0.000 | 0.104 | Floor draws out on off-black; vermilion ball drops with stretch, dotted trail, 3 bounces with squash, 7 radial ticks and floor wave ripples; final bounce squashes into a full vermilion field. | `bounce-ball.tsx` / `bounce-ball-v2` | Land on the beat, Change the shape / keep the material, Keep one beat, Move the sound with the object |
| 2 | `02 TYPE` | 0.104 | 0.199 | `MAKE` slams up at full width, then squeezes left as `IT` pushes in with a clear word space; `MOVE.` enters flush left at the same size to fill the line; camera zooms smoothly through the warm-paper full stop until paper fills the frame. | `type-slam.tsx` / `type-slam-v2` | Land on the beat, Push in on key words, Speed ramps, Hold the big word for a beat |
| 3 | `03 FORM` | 0.199 | 0.294 | Vermilion shape morphs through circle, square, triangle, cross, 12-point star, clover and hexagon on a paper crosshair grid with lagged blue/yellow shadows and live bounding-box readouts; lands on a tilted center square. | `shape-morph.tsx` / `shape-morph-v2` | Match the shape across the cut, Change the shape / keep the material, Lead the eye with one color |
| 4 | `04 DEPTH` | 0.294 | 0.398 | Hard cut to royal blue while the center vermilion square stays locked and turns in 3D into a cube, splits into eight sub-cubes, twists three layers with `MotionBlur`, then bursts at the camera: a dark inner core fills the frame into off-black while outer pieces whip past the edges. | `split-cube.tsx` / `split-cube-v2` | Push in for impact, Match the shape across the cut, Change the shape / keep the material, Move the sound with the object |
| 5 | `05 SYSTEMS` | 0.398 | 0.497 | Fine 44-column halftone dot grid shaded by a lit, turning 3D torus (raymarched surface normal + key light) that breathes and fires expanding vermilion radial waves. | `halftone-pulse.tsx` / `halftone-pulse-v2` | Land on the beat, Lead the eye with one color, Keep one beat |
| 6 | `06 FLOW` | 0.497 | 0.597 | Three striped tubes (red/pink/paper, blue/paper, yellow/dark) draw looping paths weaving over and under each other with contact shadows and motion-blurred moving tips, leaving in blue, yellow, red order as a warm-paper circle grows from lower-left as the toggle knob. | `ribbons.tsx` / `ribbons-v2` | Speed ramps, Change the shape / keep the material, Move the sound with the object |
| 7 | `07 INTERFACE` | 0.597 | 0.700 | Large pointer cursor clicks a bold centered 2:1 toggle (`57% H` wide) ON with a tactile press squash, expanding left click ring and 10 right radial ticks; the toggle shrinks into a 2x2 bento dashboard with a rolling `100%` counter, rising bar chart + pink trend line, and bezier ease curve. | `toggle-dashboard.tsx` / `toggle-dashboard-v2` | Cut long tasks, Show the click then result, Change the shape / keep the material, Drop the sound before the reveal |
| 8 | `08 RHYTHM` | 0.700 | 0.800 | Eight hard-cut beats locked to 160 BPM 8th notes (`0.1875 s` each: rings, sunburst, eye, dot matrix, orbits, vinyl, speed lines, `GO`) all anchored on one constant center disc. | `rhythm-shapes.tsx` / `rhythm-shapes-v2` | Land on the beat, Match the shape across the cut, Lead the eye with one color, Keep one beat |
| 9 | `09 FIN` | 0.800 | 1.000 | `G` tumbles out while the vermilion center disc leaps up and bounces across the measured, tight-stacked heavy lockup (`MOTION` / `REEL`) and italic serif year (`'26`), coming home as the final period dot; hairline rule (`80.4% H`) draws and mono credits (`82.6% H`, clear of the bottom HUD) fade in, held to end. | `title-lockup.tsx` / `title-lockup-v2` | Change the shape / keep the material, Frame the offer with the first shot, Hold the big word for a beat, Audio leads the cut |

## Motion rules (with numbers)

- **Frame-exact 60 fps.** Write every cut as `frame / 60` with at least 9 decimals (e.g. `1.566666667`, `2.983333333`, `4.416666667`, `5.966666667`) so adjacent scenes meet with zero 1 µs gap or overlap.
- **No linear easing.** Use `expo-out` (`1 - 2^(-10t)`) for slams and pops, `back-out` (`c = 1.4–1.65`) for tactile snaps, `quart-in-out` for morphs, and `expo-in` for camera zoom wipes and explosions.
- **Speed-adaptive optical `MotionBlur`.** Scale `<MotionBlur>` samples with velocity so fast moves never break into ghost copies: use `24–26` samples (`shutter={220..240}`) for full-frame moves (dot zoom, cube camera burst, ball fill wipe), `16–22` samples (`shutter={180..210}`) for letter flies, layer twists, ribbon moving tips and toggle snaps, `8–12` for small moves, and `1` sample (`shutter={0}`) on holds so static frames stay razor sharp and render fast. Never fake motion blur with `filter: blur()`.
- **Continuous motion, deliberate holds.** Nothing sits dead for more than `0.35 s` except the settled `100%` bento beat (`0.25 s` breath before `08 RHYTHM`) and the final lockup hold (`1.85 s` with live running `MM:SS:FF` timecode).
- **Stateless deterministic rendering.** Every template is a pure function of `(time, width, height, fps)`. Never use `Math.random()`, React state or CSS animations; use a deterministic integer hash driven by `seed`.

## Sound map

- **Music bed**: 160 BPM percussive electronic pulse (`plastic music <project> upbeat --bpm 160 --from 0 --to 15 --volume 65`, or a synced electronic drum/bass bed). Drop/duck briefly at `10.25–10.48 s` (drop the sound before the 8-beat reveal) and fade out cleanly over `14.50–15.00 s`.
- **Synced SFX (`plastic sfx`)**:
  - `pop` / `hit` on ball impacts (`0.40 s`, `0.95 s`, `1.35 s`)
  - `hit` on `MAKE` (`1.567 s`), `IT` (`1.88 s`), `MOVE` (`2.30 s`)
  - `whoosh` on dot zoom (`2.82 s`), cube burst (`5.72 s`), halftone smear (`7.35 s`), knob wipe (`8.80 s`)
  - `click` on toggle press (`9.34 s`) + `ding` on `100%` lock (`10.22 s`)
  - Tight `hit` / `pop` accents on the 8 rhythm cuts (`10.50, 10.70, 10.883, 11.067, 11.25, 11.45, 11.633, 11.817 s`)
  - Final tactile `pop` + subtle `ding` when the red ball lands as the period at `12.78 s`.
- **Loudness**: target `-14 LUFS` integrated (`plastic audio loudness <project>`), no clipping above `-1 dBTP`.

## Common failures checklist

- **Visible 1-frame flash at a join**: always end the outgoing scene's wipe (`fillExit`, `zoomDotExit`, `coreFlash`, `knobWipeExit`) completely opaque 1–2 frames before the incoming scene starts, and write cut timestamps to at least 9 decimals (`frame/60`).
- **Clipped or colliding display words**: measure each word using exact glyph advance metrics for `Archivo Black` and `Playfair Display` (accounting for tracking, italic overhang, word gap and period dot), keep the rule at `80.4% H` and credits at `82.6% H` well above the bottom corner HUD (`95.6% H`), and test 4-, 6- and 12-letter words at both 1920x1080 and 1080x1920 with `plastic code check --sheet`.
- **Missing fonts**: Chromium falls back silently if Google Fonts are not installed. Run `plastic fonts install` for `Archivo Black`, `Playfair Display` and `JetBrains Mono` first, and verify the serif `'26` renders italic on the contact sheet.
- **Flat ribbons that don't weave**: drawing whole paths one after another stacks them flat. Draw each full continuous ribbon once (so there are zero internal seams), then draw short localized overpass bridges with a dark contact-shadow stroke at each crossing.
- **Wrong HUD contrast**: flip the corner labels between `#efe9dd` (on dark/blue) and `#0e0d10` (on paper/red/yellow/pink) at every background change, including inside `08 RHYTHM`.
- **30 fps export by mistake**: bare `plastic export` defaults to 30 fps. Always pass `--fps 60 --bitrate 12` and verify `nb_frames = 900` with `ffprobe`.

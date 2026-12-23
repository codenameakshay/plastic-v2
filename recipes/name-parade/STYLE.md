# Name parade: house style

Read `plastic docs editing-principles` first and lock the five glue lines in `work/glue.md` before cutting.

One brand name (`CONFIG.name`, 3 to 14 letters, one or two words), shown as if by a hundred different companies across the decades. Each mark is a complete identity with its own lettering, custom letter joins, badge or frame, rules, and small print, sized boldly to ~88% of frame width. The reel opens with 6 single-frame white marks flashing on pure black every 8–9 frames (0–2 s) before screaming flat colour slams in. Hard cuts on a loud 144 BPM beat (`2` to `6` frames each) move in themed runs (industrial red/white/black, all outline, all italic, neon-on-black blitz), half of them carrying seeded **worn-print** or **tape-tear** damage, broken by extreme macro letter crops, a 10-step crescendo push-in, a scrolling wall of all marks at once, one full second of silence on pure black, and one crisp, calm, undamaged final mark at ~60% width.

## Format

| Thing | Value |
|---|---|
| Frame | `1920x1080` (16:9) or `1080x1920` (9:16). All 5 templates adapt cleanly to both shapes using `unit = Math.min(width, height)` and character-width-weighted auto-fitting. |
| Frame rate & length | `24 fps`, `30.0 s` default (`D`), `720 frames` exact (`18 bars` of 4/4 at `144 BPM`: 1 quarter beat = `10 frames`, 1 eighth note = `5 frames`, fast blitz = `2–3 frames`). |
| Name contract | Any brand name from `3` to `14` letters, one or two words, from `CONFIG.name`. All badges and custom joins derive initials and split halves automatically (`initials`, `initial1`, `partA`/`partB`). |
| Mark scale | Normal marks fit to **~88% of frame width** (`85–93%`, inside `90%` safe width) for both 3-letter and 14-letter names; final mark fits to **~60% of frame width** on 16:9 (`~84%` on 9:16). |
| Export | H.264, `--size 1920x1080 --fps 24 --bitrate 12 --target-lufs -14 --limiter-ceiling-dbtp -1` (`1080x1920` for vertical). |

## Type (34 lettering styles across 29 open Google Fonts + 7 custom letter joins)

Install the open Google Font families before rendering so Chromium never falls back to system fonts:

```sh
for f in "Anton:400" "Bebas Neue:400" "Archivo Black:400" "Syne:700,800" "Space Grotesk:500,700" \
  "Inter Tight:600,800" "Montserrat:700,900,900italic" "Rubik:700,900,900italic" \
  "Barlow Condensed:700,800,800italic,900italic" "Orbitron:700,900" "Audiowide:400" \
  "Alfa Slab One:400" "Roboto Slab:700,900" "Bodoni Moda:700,900,900italic" \
  "Playfair Display:700,900,700italic,900italic" "Old Standard TT:700" \
  "Fraunces:700,900,900italic" "Rammetto One:400" "Limelight:400" "Black Ops One:400" \
  "Bungee:400" "Bungee Inline:400" "Bungee Shade:400" "Monoton:400" "Silkscreen:400,700" \
  "JetBrains Mono:500,700" "Pacifico:400" "Michroma:400" "UnifrakturMaguntia:400"; do
  plastic fonts install "${f%%:*}" --styles "${f##*:}"
done
```

| Category | Families | Role & size (% of `min(W, H)`) |
|---|---|---|
| Condensed industrial | `Anton`, `Bebas Neue`, `Barlow Condensed` | Monumental bold marks (`38–66%`), step-zoom wordmark, Swiss catalog cards (`5.8%`) |
| Grotesque & geometric | `Archivo Black`, `Syne`, `Space Grotesk`, `Inter Tight`, `Montserrat`, `Rubik`, `Bungee` | Core corporate lockups (`30–54%`), custom-join wordmarks, wide-tracked sublines (`16–18%` of wordmark height), final mark |
| Slab & editorial serif | `Alfa Slab One`, `Roboto Slab`, `Bodoni Moda`, `Playfair Display`, `Old Standard TT`, `Fraunces` | 1950s–70s publishing, hardware, and heritage lockups (`26–44%`) |
| Outline, inline & neon | `Monoton`, `Bungee Inline`, `Bungee Shade`, plus stroked `Anton`/`Orbitron`/`Michroma` | S04 outline run and wall contrast tiles (`32–60%`) |
| Italic & expressive script | `Barlow Condensed` italic, `Montserrat` italic, `Bodoni Moda` italic, `Playfair Display` italic, `Fraunces` italic, `Pacifico` | S04 italic run, aero speed-wedge marks, blueprint registration marks |
| Tech, deco, stencil & blackletter | `Orbitron`, `Audiowide`, `Michroma`, `Limelight`, `Black Ops One`, `Silkscreen`, `JetBrains Mono`, `UnifrakturMaguntia`, `Rammetto One` | Decade contrast across S02/S05 blitz runs and macro crops |

**7 custom letter joins (`mark-parade.tsx`, `kind: 'join'`, `joinId: 0..6`)** — work cleanly for any 3–14 letter name:
1. `0` (`swap-shape`): swaps one letter (`O`/`A`/`V`/`I`/`D` or mid-letter) for a cap-height geometric shape (`target ring`, `triangle`, `signal bar`, or `notched diamond`) in accent ink.
2. `1` (`shared-crossbar`): runs a continuous horizontal crossbar rail across the midline of all letters with crisp background keyline cutouts top and bottom.
3. `2` (`cut-through`): slices straight through all letters with a clean horizontal razor cut and subtle upper-half horizontal shear (`+5.5%` of font size).
4. `3` (`reversed-block`): punches one letter out of a solid contrasting architectural block aligned on the exact cap-height grid with surrounding letters.
5. `4` (`stacked-halves`): stacks `partA` over `partB` (width-matched, ratio-clamped for short names) beside a full-height vertical pillar emblem.
6. `5` (`step-scale`): steps each letter progressively upward in size (`0.62x -> 1.28x`) along a shared baseline above an ascending wedge rule.
7. `6` (`boxed-tiles`): reverses every letter out of its own tight solid square/tall tile spanning ~88% width.

Optical auto-fitting: `weightedLen(text, case)` weights narrow (`i/l/I/J`), normal, wide (`m/w/M/W`), and space characters before dividing `targetW` by `weightedLen * (charRatio + max(0, ls))`, capped at `maxH`. For very short names (`<= 5` chars), `shortBonusLs` gently opens tracking up to `+0.14em` so 3-letter names still command the frame without clipping vertically. Descender-bearing lowercase lockups keep `lineHeight: 0.92` and `marginTop >= 0.12 * fontSize`.

## Print & tape damage treatments (~50% of marks, never on the final mark)

Two strong, seeded analog treatments replace clean vector look across roughly half of all marks in S01–S08 (`treatment: 'print' | 'tape' | 'none'`):
- **Worn print (`treatment: 'print'`)**: ragged ink edges via SVG `<feTurbulence baseFrequency="0.036 0.048" numOctaves="3">` + `<feDisplacementMap scale="6.2">` (`8.5` on macro crops, `-12%..124%` filter region), slight offset-plate misregistration ghost (`±0.55% unit` X, `±0.32% unit` Y in contrasting channel ink), `110–120` seeded ink specks and paper dropout pinholes (`bg` and `fg` ellipses), and full-frame desaturated SVG paper/film grain (`feTurbulence baseFrequency="0.72"`, `opacity: 0.14–0.19`).
- **Tape tear (`treatment: 'tape'`)**: slices the frame into `7` uneven seeded horizontal bands (`clipPath: inset(...)`), shifting narrow tear strips sideways by `±48–160 px` with frame-to-frame tracking jitter, offsetting cyan (`CYN`) and red (`ACC`) colour-split channels by `±1.3–1.5% unit`, adding crisp horizontal dropout streaks on tear seams, and overlaying `5 px` analog scanlines.
- **Final mark (`final-mark.tsx`)**: strictly undamaged (`none`) — razor-clean white architectural plaque on pure `#000000` black.

## Colour & photosensitivity safety

All colours come from `CONFIG.colours`:

| Key | Default hex | Role |
|---|---|---|
| `black` | `#000000` | Primary ground in opening flashes, fastest blitz runs, silence beat, and final mark |
| `white` | `#F5F5F5` | Crisp print stock paper white |
| `accent` | `#F81420` | Hero brand accent (replace with any brand hex such as `#E4572E` to shift all hero runs, derived tints, and chromatic splits) |
| `magenta` | `#FF00B8` | Flat print neon |
| `green` | `#14F44E` | Acid green ink & outline run ground |
| `yellow` | `#F8E800` | Industrial yellow ground & wall |
| `cyan` | `#00E8F8` | Process cyan & tape/RGB split channel |
| `blue` | `#1424FF` | Cobalt blue italic run & wall |
| `orange` | `#FF6400` | 70s hardware orange |
| `violet` | `#8808FF` | High-voltage purple |

**Photosensitivity rule (WCAG 2.3.1 Three Flashes or Below Threshold):**
Never flash full-screen saturated red (`accent`) or bright white faster than `3 times per second` (`< 8 frames` at `24 fps`). In this recipe:
- Opening 1-frame white marks on pure black (`0–2 s`) space `8–9 frames` apart (`f = 0, 8, 17, 25, 34, 42`, strictly `<= 2.5 Hz` general flash rate, low partial-frame coverage).
- All rapid `2f–3f` cuts (`S05` blitz, `S06` fast glitch crops, and `S07` late step-zoom beats) **hold a dark `#000000` ground** while only the foreground logo ink swaps across vivid neon colours.
- Whenever a solid bright or saturated ground (`white`, `accent`, `yellow`, `green`, `cyan`, `magenta`, `blue`) is used, it is either held across `2+` consecutive cuts (`>= 10–15 frames`) or separated by dark grounds so full-screen bright/red transitions stay strictly `<= 3.0 Hz`.

## Scene grammar (fractions of D = 30.0 s, 720 frames @ 24 fps)

| # | Scene | From | To | Frames | What happens | Template | Editing rules used |
|---|---|---|---|---|---|---|---|
| S01 | Opening | `0.0000` | `0.1111` | `80` | `0–2.0 s` (`48f`): 6 single-frame white marks on pure black spaced every `8–9f` (`f=0,8,17,25,34,42`) in different sizes (`58–90%`) and places (top-left, top-center, center, mid-right, bottom-left, center-full), 4 with worn-print edges. `2.0–3.33 s` (`32f`): screaming flat colour slams in (`6–7f` cuts) with Venetian black/yellow swap, hollow red/white + tape-tear swap, and worn-print sunrise company lockup. | `mark-parade.tsx` (`opening`) | 2 Beat sync, 5 Match cuts, 8 Colour, 10 Rhythm, 12 Callbacks |
| S02 | Industrial Run | `0.1111` | `0.2222` | `80` | `16` complete company marks at `5f` (`0.208 s`, eighth note) cuts sized to ~88% width, showcasing all 7 custom letter joins (`swap-shape`, `shared-crossbar`, `reversed-block`, `cut-through`, `step-scale`, `stacked-halves`, `boxed-tiles`), sheets/aero/sunrise/aperture heroes, and ~55% worn-print & tape-tear damage. | `mark-parade.tsx` (`industrial`) | 1 Pacing, 2 Beat sync, 5 Match cuts, 7 Motion design, 8 Colour, 10 Rhythm |
| S03 | Macro Crops I | `0.2222` | `0.3333` | `80` | `14` extreme macro crops (`0.92–1.18x unit` height) where 2–4 letters bleed off every edge, sliding with `MotionBlur`, splitting in horizontal bands, echoing as concentric outlines, swapping white/accent across cuts, with worn-print specks/misregistration and tape-tear bands on ~55% of cuts. | `macro-crops.tsx` (`crops-1`) | 2 Beat sync, 4 Camera, 6 Speed ramps, 7 Motion design, 11 Sound bridges |
| S04 | Outline & Italic Runs | `0.3333` | `0.4444` | `80` | Two themed `40f` runs at `5f` per mark: first `8` marks are all-outline/inline/wireframe/shared-crossbar/stadium/blueprint; next `8` marks are all-italic/speed-bar/script/cut-through/step-scale, half carrying worn-print or tape-tear treatments. | `mark-parade.tsx` (`outline`) | 2 Beat sync, 5 Match cuts, 7 Motion design, 8 Colour, 10 Rhythm |
| S05 | Neon Blitz & Index Cards | `0.4444` | `0.5833` | `100` | `36` ultra-fast `2f–3f` cuts cycling through all 34 fonts, 18 badges, 12 heroes, and 7 custom joins on pure `#000000` dark ground (photosensitivity safe, ~60% print/tape treated), punctuated every `7` cuts by calm `6f` Swiss catalog index cards. | `mark-parade.tsx` (`blitz`) | 1 Pacing, 2 Beat sync, 6 Speed ramps, 8 Colour, 10 Rhythm |
| S06 | Macro Crops II | `0.5833` | `0.6667` | `60` | `14` rapid `4f–5f` macro crops featuring RGB cyan/accent chromatic split, tape-tear horizontal bands, worn-print stencil crops, and whip-slides with `MotionBlur` on dark and held cobalt/violet grounds. | `macro-crops.tsx` (`crops-2`) | 2 Beat sync, 4 Camera, 6 Speed ramps, 11 Sound bridges |
| S07 | Step-Zoom Crescendo | `0.6667` | `0.7361` | `50` | `10` exponential `5f` steps (`1.00x -> 2.48x`) opening at ~88% width and pushing straight into one ribbon monogram + tall condensed lowercase lockup, holding `accent` ground for steps `0–2` then switching to `#000000` with neon ink swaps and alternating print grain. | `step-zoom.tsx` | 2 Beat sync, 4 Camera, 5 Match cuts, 7 Motion design, 10 Rhythm |
| S08 | Wall of All Marks | `0.7361` | `0.8472` | `80` | `5` dense counter-scrolling rows (`8` rows in 9:16) of `25+` distinct marks (including custom-join tiles) moving simultaneously with `MotionBlur`, cutting across archival-grained B&W (`22f`), yellow/cobalt (`22f`), a calm black catalog card (`10f`), and accelerating cyan/acid-green on black (`26f`). | `mark-wall.tsx` | 4 Camera, 6 Speed ramps, 8 Colour, 10 Rhythm |
| S09–S10 | Silence & Final Mark | `0.8472` | `1.0000` | `110` | `24f` (`1.000 s`) total silence on pure `#000000` black, then `86f` (`3.583 s`) calm, clean centered architectural final lockup (**~60% width** on 16:9, `~84%` on 9:16) with geometric emblem, crisp wordmark, and a tag behind a hairline rule — 6f settle then rock-steady undamaged hold. | `final-mark.tsx` | 9 Silence, 12 Callbacks, 13 Hold a shot |

## Motion rules (with numbers)

- **Exact 24 fps integer frames**: Every template uses the `frame` prop (`round(time * 24)`) for cut boundaries, and `timeline.tsx` places all 9 clips at full-precision `n / 24` seconds (`0`, `80/24`, `160/24`, `240/24`, `320/24`, `420/24`, `480/24`, `530/24`, `610/24`, `720/24`) so zero gaps or overlaps exist.
- **No linear easing**: Every slide, zoom, and cut settle uses cubic `ease-out` (`1 - (1 - u)^3`) or crisp root settle (`1 - u^0.5`). Multi-frame marks receive a subtle `1.016 -> 1.000` 2-frame landing micro-settle; 1-frame opening flashes render at `1.000` with zero settle lag.
- **Real optical `MotionBlur` (only on moving elements)**:
  - Fast horizontal macro slides (`macro-crops.tsx` `whip-slide`, `split-band`, `scan-slice` when not tape-torn): `shutter={120}`, `samples={18}`, `fps={24}`.
  - Counter-scrolling logo wall (`mark-wall.tsx`): `shutter={140}`, `samples={8}`, `fps={24}`.
  - Crisp static marks, step-zoom holds, and final mark render directly with no `MotionBlur` wrapper. Never fake motion blur with `filter: blur()`.

## Sound map (no voice)

- **Tempo**: `144 BPM` locked to `24 fps` (`10f` quarter beat, `5f` eighth note).
- **Opening hits & drum machine (`0.000–25.417 s`)**: Start the music bed with `plastic music <project> upbeat --bpm 144` (or `plastic stock "hard industrial electronic drum loop" --audio --category music` as an alternative), layered with six sharp shutter + tight sub-kick hits locked to the exact 1-frame white opening flashes (`f=0, 8, 17, 25, 34, 42`), then a full driving drum-machine kick, crisp tape snare, metallic 16th hi-hats, gritty overdrive bass, and analog tape hiss slamming in at `f=48` (`2.000 s`). Drops briefly on the Wall's catalog card (`23.917–24.333 s`).
- **Shutter clicks & bridges**: Alternating-pan mechanical camera shutter clicks synced to every `2f–5f` cut in the blitz runs and step-zoom, plus low-pass tape whooshes bridging the sliding macro crops.
- **Total silence drop (`25.417–26.417 s`, frames `610–634`)**: `10 ms` clickless fade right before frame `610`, then `1.000 s` of absolute digital silence on pure black.
- **Final mark (`26.417–30.000 s`, frames `634–720`)**: One soft mechanical click + subtle warm analog tape fifth/octave chord fading smoothly to silence by `29.85 s`.
- **Master loudness**: `--target-lufs -14 --limiter-ceiling-dbtp -1`.

## Templates (`<project>/recipe/templates/`)

Copy each template into `work/scenes/`, edit only its `CONFIG` block, and verify with `plastic code check <file> --width <W> --height <H> --fps 24 --duration <D> --at ... --sheet <png>` at both `1920x1080` and `1080x1920`.

| Template | Purpose | Key `CONFIG` fields |
|---|---|---|
| `mark-parade.tsx` | Core 34-font × 18-badge + 13-hero + 7-custom-join engine + worn-print/tape-tear treatments + Swiss catalog cards | `name`, `smallprint`, `colours`, `seed`, `catalogNumbers`, `runMode` (`opening`/`industrial`/`outline`/`blitz`/`custom`), `cuts`, `fps`, `duration` |
| `macro-crops.tsx` | Extreme `0.92–1.18x` letter crops (Venetian, whip-slide, split-band, concentric, stencil, RGB split, scan-slice) with worn-print & tape-tear | `name`, `colours`, `seed`, `variant` (`crops-1`/`crops-2`/`custom`), `cuts`, `fps`, `duration` |
| `step-zoom.tsx` | 10-step exponential beat push-in opening at ~88% width on ribbon monogram + condensed wordmark | `name`, `subline`, `colours`, `framesPerStep`, `totalSteps`, `fps`, `duration` |
| `mark-wall.tsx` | 5-row (8-row portrait) counter-scrolling wall of 25+ marks (including custom-join tiles) + catalog card intercut | `name`, `smallprint`, `catalogLabel`, `catalogNumber`, `colours`, `seed`, `fps`, `duration` |
| `final-mark.tsx` | Pure black silence hold + calm, clean centered architectural final lockup (~60% width on 16:9, ~84% on 9:16, zero damage) | `name`, `colours`, `final_mark` (`tag`, `lowercase`, `showEmblem`, `emblemPath`), `silenceFrames`, `fps`, `duration` |

## Common failures checklist

- **Undersized marks or cramped margins**: Capping `maxH` too low shrinks 6–8 letter condensed marks to 55–70% width; underestimating uppercase glyph width clips wide serifs/grotesques. Keep `weightedLen` and calibrated `cr` values so marks land cleanly near **88% width** (and final mark near **60% width**) for 3-letter and 14-letter names.
- **Clean-vector monotony**: Omitting `treatment: 'print'` / `'tape'` makes the reel look sterile compared to filmed/printed archival marks. Keep one of the two treatments active on ~50% of marks across S01–S08 and strictly off on `final-mark.tsx`.
- **Photosensitive strobe in fast cuts**: Flashing bright white or saturated red full-screen faster than `3 Hz`. Keep opening 1-frame white marks spaced `8–9f` apart on pure black, hold `#000000` grounds during `2f–3f` blitz runs, and verify flash rate `<= 3.0 Hz` on exported video.
- **Descender collision with tracked subline**: Keep `lineHeight >= 0.92` and `marginTop >= 0.12 * fontSize` on lowercase lockups.
- **Ghost copies in sliding macro crops**: Keep `samples={18}` (`shutter={120}`) on fast slides and omit `MotionBlur` on static holds.
- **Missing Google Fonts**: Run the `plastic fonts install` loop before rendering and inspect the contact sheet.
- **Audio bleeding into the silence beat**: Trim all music/drum beds cleanly before `25.417 s` (`frame 610`) so `25.417–26.417 s` is absolute digital silence.
- **Rounded cut timestamps or boundary `look` probes**: Use exact `n / 24` expressions in `timeline.tsx` (`--eval`) and pass mid-frame times `(frame + 0.5) / 24` to `plastic look --at`.

# Fair share: house style

Read `plastic docs editing-principles` first and lock the five lines in `work/glue.md` before building.

A tactile 3D physics product film that shows how one whole is divided across 2 to 5 glass vessels. It opens with a thumb-stop hook (a tight rack-focus macro of the first glazed ceramic ball rolling toward the lens on 16:9, or sharp packed motion on 9:16 via `openHook: "flood"`), sends the first ball through a pivoting brushed-brass gate into its vessel, seeds every share (optionally equal first with `equalSeedCount`), then unleashes a dense 3-wide packed flood down a sweeping dark walnut ramp. Twin XY-plane brass rails cradle every ball cleanly on top of the rails to its exact exit lip. A slow-motion macro stretches mid-film with subtle sub-frame motion blur, the music drops silent for the lone last ball (which can hesitate over one vessel before turning to its real target via `lastBall`), and the calm ending holds for at most 2 s with the title and optional mark fading in above the ramp.

## Format

| Thing | Value |
|---|---|
| Frame | `<W>x<H>` — `1920x1080` (16:9 wide default) or `1080x1920` (9:16 tall portrait, using `"layout": "tall"` in `bake.mjs`). |
| Safe area (9:16) | Keep key subjects inside `8%–86%` of the width and `12%–78%` of the height. In wide shots vessels sit at `62%–80%` height and span `8%–90%` width with no empty floor below; the ramp fills the upper `55%`. |
| Frame rate & length | `<FPS>` (`30` default), `D` from `12 to 28 s` wide (`24.0 s` default) or `10 to 28 s` tall (`18–20 s` for reels). Shorter films work when tightening `floodStartTime`, `floodDuration`, and `lastBall.stall`. Physics baked at `240 Hz` fixed substeps via `bake.mjs`. |
| Export | H.264, `--size <W>x<H> --fps <FPS> --bitrate 12 --target-lufs -14 --limiter-ceiling-dbtp -1` (add `--code-workers 1` on a low-memory machine). |

## Vessels, type and colour

- **Vessels (global `vessel` or per-share `shares[i].vessel`)**: Mix `"jar"`, `"tumbler"`, `"wine"`, and `"bowl"` on one table with optional per-share `r`, `rimY`, and `floorY`.
  - `"jar"`: straight borosilicate apothecary jar (`rTop = rBot = r`).
  - `"tumbler"`: tapered rocks/highball glass (`rBot = 0.84*r`, `rTop = 1.04*r`, `floorY >= 0.13`).
  - `"wine"`: stemmed crystal tulip glass (`floorY >= 0.56`, `rMax = 1.08*r`, `rTop = 0.88*r`).
  - `"bowl"`: wide low flared vessel (`rMax = 1.18*r`, `rimY = 0.72*hBase`, `floorY >= 0.11`).
- **Default balls**: `ballRadius: 0.123` (or `0.116–0.120` for tighter 9:16 sets), glazed ceramic (`roughness: 0.23`, `clearcoat: 0.88`, `clearcoatRoughness: 0.14`) with baked per-ball contact AO. Raise `CONFIG.aoFloor` (default `0.32`, e.g. `0.48–0.56`) and `CONFIG.exposure` (default `0.96`, e.g. `1.04`) when using bright saturated brand palettes.
- **Rooms (`CONFIG.room`)**:
  - `"dark"` (default): honed dark charcoal slate plinth (`#1A1816` / `#131110`), warm stone-tile bay (`#36302B`), quiet dark marble checker floor (`#2B2622` / `#100E0C`), dark walnut ramp (`#5C402E`), brushed brass hardware (`#C89B4F`).
  - `"light"`: warm limestone gallery (`#DCD6CC` bg, `#D6CFC3` walls, `#24211E` honed dark plinth).
- **Glass shader**: Custom Fresnel `ShaderMaterial` — clear center (`alpha ~0.022`), crisp refractive edge, subtle green borosilicate base tint, and one bent skylight window reflection. Ceiling sits at `y = 13.0` (wall height `16.0`) so pulled-back 9:16 overhead shots stay unobstructed.

| Role | Font (`CONFIG` key) | Weight | Size & placement |
|---|---|---|---|
| Vessel number | `displayFont` (`"Plus Jakarta Sans"`) | 700 | **16:9**: `>= 5.6%` of height, etched on front glass above the highest final pile at identical height across all vessels (hidden in top-down). **9:16**: `>= 7.0%` of width (`clamp(0.072*W, 66, 98)`), centered on the dark slate plinth fascia in front of the vessels (`y = -0.34`), never on the rim or ramp. Counts in whole `countStep` steps (default `1`) and always ends on exact value (`valuePrefix`, `valueSuffix`, `valuePerBall`). |
| Share word | `bodyFont` (`"Inter"`) | 600 | **16:9**: `28–30%` of number size. **9:16**: `>= 3.6%` of width (`clamp(0.036*W, 36, 48)`), uppercase. |
| End title & mark | `displayFont` / `bodyFont` | 600 / 500 | Ending only (`endTitleStart: null` auto-sets the last `min(2.0 s, 16% of D)`). Scales automatically to fit any title length inside the top safe zone (`13%` on 9:16) over a soft full-width gradient band. Optional SVG mark (`markPath` + any `markViewBox` + `markColor`) or image asset (`assets.logo`). |

Install Google Fonts before rendering:
```sh
plastic fonts install "Plus Jakarta Sans" --styles 400,500,600,700
plastic fonts install "Inter" --styles 400,500,600,700
```
**Custom brand fonts**: See `plastic docs fonts`. Install local font files as `plastic-<Family>-<weight>.ttf` in `~/Library/Fonts` and set `CONFIG.displayFont` / `CONFIG.bodyFont`. Never inline `<style>@font-face</style>` inside the TSX graphic — remounting sibling `<style>` tags breaks frame-order determinism in `plastic graphic`.

## Scene grammar (fractions of total length D)

### Wide (16:9 default)
| # | Scene | Job | From | To | Camera & action | Editing rules |
|---|---|---|---|---|---|---|
| 1 | Opening ball | Hook | `0.000` | `0.100` | Tight macro straight ahead of Ball #1 rolling toward the lens; racks from `openBlur: 9.5 px` to sharp with wood tap; no title. | Beat sync, Camera, Silence, Hold a shot |
| 2 | First ball lands | Turn | `0.100` | `0.185` | Tracks Ball #1 through the pivoting brass gate and down twin rails into its vessel (`0 -> 1`). | Beat sync, Product demos, Camera |
| 3 | Seed vessels | Build | `0.185` | `0.285` | Front-3/4 wide as 10 balls (or `equalSeedCount` per vessel) seed every share early. | Pacing, Beat sync, Match cuts |
| 4 | Packed flood | Escalate | `0.285` | `0.405` | Low ramp-side macro watching 3–4 glossy balls abreast pack the walnut ramp. | Pacing, Camera, Speed ramps, Rhythm |
| 5 | Top-down fan | Scale | `0.405` | `0.492` | Overhead view straight through the brass fan into the filling vessels (labels hidden). | Camera, Match cuts, Motion design, Rhythm |
| 6 | Slow-motion drop | Touch | `0.492` | `0.618` | Tight macro at rail lips & rims; smooth time ramp `1.0x -> 0.28x -> 1.0x` with subtle motion blur. | Beat sync, Speed ramps, Silence, Sound bridges |
| 7 | Rising levels | Reveal | `0.618` | `0.740` | Low front glide across all vessels showing bold numbers & fill-height contrast. | Camera, Colour, Rhythm |
| 8 | Last ball | Payoff | `0.740` | `0.875` | Music drops silent; lone final ball rolls down, optionally hesitates over `lastBall.hesitateOver`, then lands in `lastBall.target`. | Beat sync, Silence, Sound bridges, Hold a shot |
| 9 | Calm callback | Ending | `0.875` | `1.000` | Serene wide pullback, settled vessels, uniform brass, title & mark fading in for the last `<= 2 s`. | Callbacks, Hold a shot |

### Tall fast-flood (9:16 default)
Cuts `[0.0, 0.08, 0.155, 0.225, 0.40, 0.50, 0.61, 0.73, 0.86, 1.0]` keep every pre-flood wide shot at or under `1.6 s` (for a `20 s` reel) and pack the ramp by roughly one third of the film. Shot 1 opens sharp (`openBlur: 0` default) and supports `openHook: "flood"` (best paired with an early `floodStartTime` so balls enter frame 1 immediately).

## `bake.mjs` config keys

| Key | Default | Meaning |
|---|---|---|
| `seed` | `20251225` | Deterministic PRNG seed. |
| `fps`, `duration` | `30`, `24.0` | Project frame rate and total length in seconds. |
| `layout` | `"wide"` | `"wide"` (16:9 curved studio ramp) or `"tall"` (9:16 ramp descending from top frame). |
| `vessel` | `"jar"` | Default vessel shape: `"jar" \| "tumbler" \| "wine" \| "bowl"`. |
| `shares` | 5 shares | Array of `2 to 5` entries: `{ label, count, color, vessel?, r?, rimY?, floorY? }`. |
| `wholeLabel`, `unitLabel` | `"24 hours"`, `"balls"` | The whole and what one ball is called. The end title shows both ("24 hours", "240 balls") unless `title` / `subtitle` say otherwise. |
| `valuePrefix`, `valueSuffix`, `valuePerBall` | `""`, `""`, `1` | Formats vessel readouts (e.g. `"$"`, `"%"`, `"L"`, `"h"`). |
| `ballRadius` | `0.123` | Ceramic ball radius in world units. |
| `jarRadius`, `jarHeight`, `jarFloorY`, `jarSpacing` | `0.56`, `2.02`, `0.085`, `1.32` | Shared base vessel dimensions and spacing (uniform spacing when vessels match; auto width-aware spacing when mixed). |
| `slowMo` | `{start: null, end: null, factor: 0.28}` | Smooth slow-motion window in video seconds. `null` follows the slow-motion shot (`0.492*D` to `0.617*D`) from 12 s up; shorter films get none unless you set both times. |
| `firstBallJar`, `lastBallJar` | `0`, `4` | Vessel index receiving Ball #1 and the final ball. |
| `lastBall` | `null` | Optional `{ target, hesitateOver, stall }` — last ball pauses and tips toward `hesitateOver`, then returns and lands in `target`. |
| `equalSeedCount` | `0` | When `> 0`, puts this many equal balls in every vessel before diverging. |
| `firstBallTime` | `0` | Release time (sim seconds) of Ball #1. Keep `0` for a macro opening: before the release the camera has nothing to follow. |
| `tenStartTime`, `tenGap` | `null` | Auto fraction of `duration` (`0.09*D` tall, `0.144*D` wide). |
| `floodStartTime`, `floodDuration` | `null` | Auto fraction of `duration` (`0.18*D` / `0.34*D` tall, `0.231*D` / `0.267*D` wide). |
| `lastBallGapAfterFlood` | `null` | Auto pause after flood before the final ball. |

## `templates/fair-share.tsx` `CONFIG` keys

- **Text & mark**: `title` (`null` -> `wholeLabel`), `subtitle` (`null` -> ball count, `""` hides it), `markPath` (`""`), `markViewBox` (`"0 0 100 100"`, honors aspect ratio for any viewBox), `markColor` (`null` -> uses `accent`), optional image prop `assets.logo`.
- **Palette & room**: `accent`, `room` (`"dark" \| "light"`), `aoFloor` (`null` -> `0.32`), `exposure` (`0.96`).
- **Labels & vessels**: `vessel` (`null` -> baked), `valuePrefix`, `valueSuffix`, `valuePerBall`, `countStep` (`1`), `labelOverrides`, `colorOverrides`.
- **Timing & lens**: `endTitleStart` (`null` -> `D - min(2.0, 0.16*D)`), `openHook` (`"macro" \| "flood"`), `openBlur` (`null` -> `9.5` wide, `0` tall), `dofStrength` (`1.0`), `grainOpacity` (`0.036`), `motionBlurSteps` (`5`, skipped on slow macro opening, velocity threshold `0.085`), `dustMotes` (`true`, soft radial alpha texture), `cuts` (`null` -> auto wide/tall fractions).
- **Fonts**: `displayFont` (`"Plus Jakarta Sans"`), `bodyFont` (`"Inter"`).

## Motion, lens & physics rules

- **Exact twin-rail riding**: `sampleChuteSpline` flips chute normals upward (`N.y >= 0`) so balls ride strictly **on top** of both left-going and right-going brass rails. Adjacent fan lanes receive a subtle `z` stagger tapering to `0` at vessel lips so outer rails never cross inner balls.
- **Zero `$` replacement bugs**: `build-scene.mjs` uses function replacers so `$&`, `` $` ``, and `$'` in titles or subtitles pass through verbatim.
- **Motion blur & dust**: Motion blur skips the opening macro and emits ghosts only when speed is `0.085..0.72` (offset `-0.38`, opacity `0.11`). Dust motes use a `32x32` radial-gradient alpha `dataTexture` so macro shots stay free of square sprites.
- **Sound (`synth-audio.mjs`)**: 48 kHz stereo foley generated from `baked.hits.json` (wood knock, brass clink, glass ping, ceramic click, gate tick), stereo panned by world X, pitch-stretched in slow-motion, layered under a quiet `plastic music <project> calm` bed entering with the flood and cutting silent before the last ball. Export `--target-lufs -14 --limiter-ceiling-dbtp -1`.

## Files in this recipe

| File | Purpose |
|---|---|
| `bake.mjs` | Zero-dependency deterministic physics solver, mixed vessels, last-ball hesitation, AO baker (`--config`, `--out`, `--hits`). |
| `synth-audio.mjs` | Zero-dependency 48 kHz stereo hit-list audio synthesizer (`--hits`, `--out`). |
| `build-scene.mjs` | Embeds `baked.json` and optional `CONFIG` overrides safely into a runnable TSX graphic. |
| `templates/fair-share.tsx` | Three.js `InstancedMesh` product-film template (mixed vessels, dark/light room, Fresnel glass shader, AO ceramic balls, soft dust, plinth labels at 9:16, mark slot, 16:9 & 9:16 rigs). |

## Common failures checklist

- **Last ball stuck or landing during the end title**: Check `bake.mjs` stdout for `PASS`, `Floating: 0`, and no late-landing warning (`lastLand <= 0.88 * D`). On short `6–9 s` reels, shorten `floodStartTime`, `floodDuration`, and `lastBall.stall`.
- **Bright brand colours look muddy**: Raise `CONFIG.aoFloor` to `0.48–0.56` and `CONFIG.exposure` to `1.04`.
- **Custom brand font triggers `nondeterministic-render`**: Install the `.ttf` file in `~/Library/Fonts` (`plastic docs fonts`); never inline `<style>@font-face</style>`.
- **Labels clipped or overlapping rims at 9:16**: Always bake with `"layout": "tall"` so `fair-share.tsx` puts numbers on the dark slate plinth fascia (`>= 7%` W) and uses the tall camera rig.
- **Overfilled bowls or vessels**: Remember `"bowl"` uses `rimY * 0.72`; check `bake.mjs` `Fill heights` against each vessel's rim.
- **Rail clipping**: Re-bake after changing `ballRadius`, `shares[i].vessel`, `shares[i].r`, or `jarSpacing` so `chuteFrames` match the twin brass rods.

# Product orbit launch film: house style

A 31-second, 50 fps industrial-design 3D product launch film set in endless near-white studio space (`#F6F6F6`). Any small hardware object — a lamp, speaker, bottle, camera, or handheld audio device — floats weightless through extreme macro bevel glides with thin rim lighting, beat-synced colourway swaps, a three-colour geometric flower orbit, a single-axis mid-air exploded hardware stack configured from a list of internal parts, a hinged open chassis ringed by a pulsing 12-dot clock, a dot-matrix signal beam passing through the body, hairline technical callouts, a three-colour family line-up, and a calm geometric closing mark.

The default configuration demonstrates the style with an invented pocket voice recorder (**Pebble One**: `body: "tall"`, `surface: "polymer"`, `loop: true`, `face: { slot: "grille", dial: "audio", button: true }`, and an 8-layer acoustic stack). Swap `CONFIG` alone to turn the same choreography into a round satin-aluminium bedside lamp, a square optical camera, an insulated bottle, or any compact consumer object.

Read `plastic docs editing-principles` first and lock your five glue lines (`work/glue.md`) before touching a template.

## Format

| Thing | Value |
|---|---|
| Default frame | `1920x1080` (16:9), `50` fps, `1550` frames (`31.00` s). |
| Vertical frame | Every template adapts automatically to `1080x1920` (9:16), pulling the camera back for full horizontal clearance across `tall`, `square`, and `round` bodies (with or without `loop`), keeping the outgoing signal beam clear of the loop, and stacking the lineup lockup cleanly above the three units inside phone safe margins. |
| Timeline layout | One video track (`scenes`) with seven back-to-back `<code>` items (six Three.js scenes + one pure HTML/SVG endmark) on exact 50 fps boundaries (`frame / 50`, exact `0.02 s` increments), zero overlap. |
| Export | H.264, `--size <W>x<H> --fps 50 --bitrate 12 --target-lufs -14 --limiter-ceiling-dbtp -1`, stereo 48 kHz. |

## Type and colour

| Role | Font | Weight | Size (% of short side) | Colour |
|---|---|---|---|---|
| Lower-corner spec headline (big line) | `IBM Plex Mono` | `500` | `4.9%` (`5.6%` 9:16), tracking `0.11em`, ALL CAPS | `#3A3C40` |
| Lower-corner spec detail (small line) | `IBM Plex Mono` | `300` | `2.7%` (`3.1%` 9:16), tracking `0.13em`, ALL CAPS | `#7A7E86` |
| Technical callout tags | `IBM Plex Mono` | `500` | `1.85%` (`2.4%` 9:16), tracking `0.10em`, ALL CAPS | `#3F434A` |
| Family line-up title & closing wordmark | `Space Grotesk` | `700` | `7.8%` lineup / `5.8%` endmark (auto-fits 3 to 14+ chars) | `#2C2E33` |

Install the required Google Fonts before rendering so Chromium never falls back to system fonts:

```sh
plastic fonts install "Space Grotesk" --styles 400,500,600,700
plastic fonts install "IBM Plex Mono" --styles 300,400,500,600,700
```

| Token | Value | Job |
|---|---|---|
| Endless studio backdrop | `CONFIG.studioBg` (`#F6F6F6`) | Seamless cyclorama white. Keep `<Canvas gl={{ alpha: true }}>` transparent over the CSS backdrop so WebGL ACES tone-mapping never shifts the white background or causes cut seams. |
| Hero body | `CONFIG.bodyColor` / `colours[0].body` (example: Bone `#F5F2EA`) | Primary shell colour. Lit faces reach luminous near-white while shaded sides drop to clear mid-grey via deep negative-fill studio flags. |
| Hero accent | `CONFIG.accent` (example: Saffron `#E09F1F`) | Single vivid colour leading the eye: front accent button (or minimal status jewel), dial accent highlight, loop flecks, battery label stripe & voltage, clock beat dot, signal pulse lead dots, callout anchors, lineup rule, and closing mark. Leave `colours[0].accent: ""` to inherit `CONFIG.accent` everywhere. |
| Family colourways | `CONFIG.colours` (3 entries of `{ name, body, accent, loop }`) | Example recorder trio: Bone `#F5F2EA`+Saffron `#E09F1F`, Deep Forest `#203A2F`+Coral `#E86B58`, Plum `#44263D`+Pale Blue `#8ABCE6`. |
| Internal hardware (`parts`) | Selectable axial parts in `exploded-core.tsx` | `"gasket"`, `"coil"`, `"magnet"`, `"board"`, `"cell"`, `"frame"`, `"led"` (12-emitter warm LED ring on a white ceramic disc), `"lens"` (optical glass lens in a matte-black barrel), `"insulation"` (double-wall brushed stainless steel inner cup). Spacing adapts automatically to list length. |

### Mapping a flat list of 2 to 4 colours into `CONFIG`

When the user supplies a flat list of 2 to 4 hex colours (for example `#E4572E, #F2C14E, #2F4858, #F5F2EA`):

1. **`bodyColor` (`colours[0].body`)**: pick the lightest neutral (or lightest colour) so the hero object sculpts cleanly against `#F6F6F6` (e.g. `#F5F2EA`).
2. **`accent` (`CONFIG.accent`)**: pick the most vivid saturated colour (e.g. `#E4572E`), and leave `colours[0].accent: ""` so every scene inherits `CONFIG.accent`.
3. **`loopColor` (`colours[0].loop`)**: use a slightly darker, muted shade of `bodyColor` (or a secondary neutral if present).
4. **Companion `colours[1]` and `colours[2]`**:
   - **4 colours**: use the two remaining colours (e.g. `#2F4858` and `#E4572E` or `#F2C14E`) as companion bodies and pair each with a contrasting accent from the palette (e.g. `#2F4858` + `#F2C14E`, `#E4572E` + `#F2C14E`).
   - **3 colours**: use the third colour as `colours[1].body` (paired with `accent`), and a deeper tone of `accent` or the third colour as `colours[2].body` (paired with a crisp contrasting accent).
   - **2 colours**: pair `bodyColor` + `accent` for `colours[0]`, a deep charcoal neutral + `accent` for `colours[1]`, and a rich dark shade of `accent` + `bodyColor` for `colours[2]`.
   - Derive each companion `loop` as a slightly lighter or muted shade of its `body`.

## Product `CONFIG` settings (shared across all seven templates)

Every template exposes the exact same product settings at the top of `CONFIG`, with one meaning each (and `calm-endmark.tsx` draws the closing mark directly from the same settings):

| Setting | Values (default first) | Meaning |
|---|---|---|
| `body` | `"tall"` \| `"square"` \| `"round"` | Outer silhouette (`tall`: 3:4 asymmetric pebble `1.72 x 2.30`; `square`: `2.02 x 2.02`; `round`: smooth 72-segment circular disc `2.12 x 2.12`). |
| `loop` | `true` \| `false` | `true` adds the brushed-steel eyelet and braided woven side loop; `false` leaves a clean unbroken outer shell (and removes the ear from the closing mark). |
| `surface` | `"polymer"` \| `"metal"` | `"polymer"`: matte bead-blasted micro-grain (`bumpMap`, `metalness: 0`). `"metal"`: satin anodized aluminium with soft, long specular highlights and zero surface grain. |
| `face.slot` | `"grille"` \| `"bar"` \| `"none"` | Top front feature: `"grille"` (11 acoustic slots), `"bar"` (flush satin capacitive touch/indicator bar), or `"none"`. |
| `face.dial` | `"audio"` \| `"sun"` \| `"ring"` \| `"none"` | Upper-middle flush dial: `"audio"` (OLED REC dot + animated EQ bars), `"sun"` (warm sunrise horizon dome), `"ring"` (multi-ring optical camera lens/aperture), or `"none"`. |
| `face.button` | `true` \| `false` | Large lower-center concave anodized accent button. When `slot: "none"`, `dial: "none"`, and `button: false` are all off, the front switches to a clean minimalist face with a precision inset hairline contour and tiny accent status jewel. |
| `parts` (`exploded-core.tsx`) | Array of part kinds, front to back | Default: `["gasket", "coil", "magnet", "board", "cell", "frame"]`. Add or substitute `"led"`, `"lens"`, or `"insulation"` to fit lamps, cameras, or bottles. |
| `cellLabel`, `cellSpec` & `cellVoltage` (`exploded-core.tsx`) | Strings (default `"LI-ION CELL"`, `"3.85V 1480MAH 5.7WH"`, `"3.85V"`) | Silkscreened on the pouch cell label. Supported characters: `A-Z`, `0-9`, space, `.`, `-`, `+` (any other character renders as space). Set `cellLabel: ""` or `cellVoltage: ""` to omit either line. |

Example presets:
- **Voice recorder (default — Pebble One)**: `body: "tall"`, `loop: true`, `surface: "polymer"`, `face: { slot: "grille", dial: "audio", button: true }`, `parts: ["gasket", "coil", "magnet", "board", "cell", "frame"]`.
- **Bedside lamp (Ember)**: `body: "round"`, `loop: false`, `surface: "metal"`, `face: { slot: "bar", dial: "sun", button: true }`, `parts: ["led", "board", "cell", "frame"]`.
- **Compact camera (Kite)**: `body: "square"`, `loop: true`, `surface: "polymer"`, `face: { slot: "none", dial: "ring", button: true }`, `parts: ["lens", "gasket", "board", "cell", "frame"]`.
- **Insulated bottle**: `body: "tall"`, `loop: false`, `surface: "metal"`, `face: { slot: "none", dial: "none", button: false }`, `parts: ["gasket", "insulation", "frame"]`.

## 3D lighting, geometry & GLB note

- **High-contrast HDR studio softbox rig**: Every 3D template builds a `128x64` `FloatType` equirectangular `DataTexture` with low base ambient (`0.10`), an overhead front-left softbox (`+7.4`), a razor-thin back-left rim strip (`+12.8`) plus secondary grazing rim (`+5.2`), and deep dark negative-fill studio flags (`-95%` right-front, `-80%` lower bounce). Keep `ambientLight` low (`0.04`) and fill light minimal (`0.05`) so both light polymer and satin aluminium read bright on the lit face, sculpted grey on the shaded side, and crisp along every rim.
- **Flush surface discipline**: All face elements sit strictly on or inside the flat front plateau (`z = +halfD`) using `polygonOffset` flush textures and embedded collars so zero parts float, detach, or cast stray edges across a full 360° rotation.
- **Smooth round curves**: `body: "round"` extrudes with `curveSegments: 72` so no polygonal facets appear along curved rims even in extreme close-ups.
- **Custom GLB slot (`CONFIG.glbModel`)**: Every 3D template includes a `glbModel: ""` slot in `CONFIG`. Plastic's sandboxed code-graphics runtime blocks Three.js loaders (`GLTFLoader`), network fetches, and binary file parsing (`unsupported-import`). Use `body`, `surface`, `face`, `loop`, `parts`, and `dims` until Plastic exposes a native GLB asset loader.

## Scene grammar (fractions of D = 31.00 s)

`structure.json` holds the same slots as data. At `D = 31.00 s` and `50 fps`, every join lands on an exact frame (`frame / 50`).

| # | Scene | From | To | Duration (s) | What happens | Template | Editing rules used |
|---|---|---|---|---|---|---|---|
| 1 | Macro orbit | `0.0000` | `0.1316` | `4.08` | Four beat-synced macro cuts: curved bevel glide with thin rim light (`0.00–1.12`), centered macro of the front accent button or primary dial (`1.12–1.88`), hero 3/4 profile revealing the configured front face (`1.88–2.96`), pull-back weightless spin landing on the `4.00 s` beat (`2.96–4.08`). | `macro-orbit.tsx` | 2 Beat sync, 4 Camera (pull back), 6 Speed ramps, 8 Colour, 10 Rhythm |
| 2 | Colour flower | `0.1316` | `0.2710` | `4.32` | Lower-right mono spec (example: `DUAL-TONE / DESIGN`): dynamic hero tilt + razor-sharp whip-spin (`0.00–0.84`), stacked 3-colour fan (`0.84–1.56`), 3 beat-locked colourway match-cuts (`1.56–2.64`), and 3-colour geometric flower orbit (`2.64–4.32`). | `colour-flower.tsx` | 2 Beat sync, 5 Match cuts, 6 Speed ramps, 8 Colour, 10 Rhythm, 11 Sound bridges |
| 3 | Exploded core | `0.2710` | `0.4142` | `4.44` | Single unit carries flower spin into diagonal push-in (`0.00–1.48`), then slides open along one Z axis into front shell, every part listed in `CONFIG.parts` (spaced automatically by count, plus corner micro-screws), and rear shell with lower-left mono fact (example: `COPPER COIL / 32-BIT CAPTURE`), closing briskly shut (`4.02–4.44`). | `exploded-core.tsx` | 1 Pacing, 2 Beat sync, 4 Camera (push in), 6 Speed ramps, 7 Motion design, 11 Sound bridges |
| 4 | Pinwheel & battery | `0.4142` | `0.6026` | `5.84` | Three colourways bloom into a 3D spinning pinwheel (`0.00–2.08`), cutting to the hero unit hinging open in mid-air while 12 orbital clock dots and a sweeping hand pulse on the 100 BPM beat (lower-right mono fact, e.g. `UP TO 48 HRS / POCKET RECORDING`), snapping shut and lifting out (`5.29–5.84`). | `pinwheel-battery.tsx` | 2 Beat sync, 5 Match cuts, 6 Speed ramps, 8 Colour, 10 Rhythm, 11 Sound bridges |
| 5 | Signal pulse | `0.6026` | `0.7368` | `4.16` | Hero tumbles into crisp 3/4 profile (lower-left mono fact, e.g. `UP TO 38dB / VOICE ISOLATION`). Pulsing dot-matrix rings stream in from the left and funnel into the device, exiting right from the body edge (never inside the loop) as one straight clean dot beam with accent lead pulses; whip-spins out (`3.72–4.16`). | `signal-pulse.tsx` | 2 Beat sync, 6 Speed ramps, 7 Motion design, 8 Colour, 11 Sound bridges |
| 6 | Callout & line-up | `0.7368` | `0.9342` | `6.12` | Precision hairline callouts (`calloutTop` / `calloutBottom`, e.g. `TOP ARRAY MIC` / `VOICE MIC`, plus lower-right mono fact) then brisk downward spin (`0.00–2.48`). Hard drop to the 3-colour family line-up swooping onto the right stage over soft contact shadow with auto-fitted `productName` + `tagline` on the left (or stacked above in 9:16) (`2.48–6.12`). | `callout-lineup.tsx` | 2 Beat sync, 4 Camera, 6 Speed ramps, 8 Colour, 9 Silence (breath before drop), 11 Sound bridges, 13 Hold |
| 7 | Calm end mark | `0.9342` | `1.0000` | `2.04` | Pure HTML/SVG cut on beat to seamless `#F6F6F6`: minimalist geometric mark drawn from `body`, `loop`, `surface`, and `face` settles smoothly over `0.48 s` and holds dead calm. | `calm-endmark.tsx` | 7 Motion design (logo from pieces), 8 Colour, 9 Silence, 12 Callbacks, 13 Hold |

## Motion rules

- **Silky weightless easing**: Use quintic ease-out (`1 - (1 - u)^5`) for landings so fast impulses glide into a long, frictionless settle on the beat. Use cubic ease-in (`u^3`) on final 0.25–0.46 s whip-spins and launches so every cut starts with the momentum of the previous shot. Never use linear motion.
- **No static shots**: Every 3D shot keeps continuous subtle orbital drift or weightless hover (`Math.sin`), never sitting dead-still for more than ~0.4 s except the deliberate calm hold in Scene 7 (`29.44–31.00 s`).
- **Sharp fast spins (no stepped ghosts)**: Keep fast 3D whip-spins razor-sharp (never render 3–5 translucent ghost copies, which show up as stepped see-through doubles). If motion blur is ever desired on a fast 3D turn, use at least 12 micro-stepped samples or keep the turn sharp.
- **Close-up depth of field**: Apply subtle optical peripheral haze on extreme macro close-ups (`macro-orbit.tsx`, `exploded-core.tsx`), dropping to `0` on full-body shots.
- **SVG + R3F stability**: Always keep sibling `<svg>` overlays mounted next to `<Canvas>` across all frames of a graphic and toggle visibility via `opacity` and inner `<g>` children. Never conditionally mount/unmount a top-level `<svg>` sibling next to `<Canvas>` across frames.
- **SVG props**: Put `strokeWidth`, `strokeLinecap`, `strokeLinejoin`, and `textAnchor` inside `style={{ ... }}`.

## Sound map

100 BPM (`0.60 s` per beat = `30` frames at 50 fps), stereo 48 kHz, exported at `-14 LUFS`, true peak `<= -1.0 dBTP`. No voiceover.

1. **Tight electronic music bed**: Start with `plastic music <project> upbeat --bpm 100 --from 4.0 --to 24.85 --volume 15` layered with clean 48 kHz 100 BPM synthesis (or use `plastic stock "minimal electronic beat" --audio --category music` as an alternative). Keep a sparse ambient pulse (`0.00–4.00 s`), locking into a tight 100 BPM dry kick + offbeat rim-snap + 16th micro hi-hat + plucked minimal minor bass (`4.00–26.60 s`), with subtle stereo tech arps during flower & pinwheel, a clean `0.38 s` silence breath right before the family drop (`24.92–25.30 s`), a warm fading pad over the family hold (`25.32–28.60 s`), and a single glassy chime tail on the end mark (`28.96–30.95 s`).
2. **Mechanical hardware SFX**: One sound per physical action — crisp micro-click on macro detail cut (`1.12 s`) and colourway swaps (`5.64, 6.00, 6.36 s`), air whooshes panning across whip-spins (`4.70, 22.40, 24.86 s`), motorized servo slide + mechanical latch on the exploded core open (`9.88 s`) and snap-shut (`12.42–12.80 s`), lid hinge open (`14.92 s`) + 6 rhythmic clock ticks on the beat (`15.40–18.40 s`), stereo-panned signal dot ticks (`19.30–22.25 s`), callout micro-ticks (`23.22, 23.48 s`), and a tight sub-hit + settle clicks on the family lineup landing (`25.32 s`).

## Templates

Copy all seven files from `<project>/recipe/templates/` into `work/`, edit only the `CONFIG` block at the top of each file, and verify every template with `plastic code check work/<file> --width <W> --height <H> --fps 50 --duration <D> --sheet <png>` at your target size (`1920x1080` or `1080x1920`).

| Template | Duration (s) | Key `CONFIG` fields |
|---|---|---|
| `macro-orbit.tsx` | `4.08` | `productName`, `accent`, `studioBg`, `body`, `loop`, `surface`, `face`, `glbModel`, `bodyColor`, `loopColor`, `dims`, `cuts` |
| `colour-flower.tsx` | `4.32` | `accent`, `studioBg`, `body`, `loop`, `surface`, `face`, `glbModel`, `factBig`, `factSmall`, `colours`, `dims`, `cuts` |
| `exploded-core.tsx` | `4.44` | `productName`, `cellLabel`, `cellSpec`, `cellVoltage`, `parts`, `accent`, `studioBg`, `body`, `loop`, `surface`, `face`, `glbModel`, `bodyColor`, `loopColor`, `factBig`, `factSmall`, `dims`, `explodeStart`, `closeStart` |
| `pinwheel-battery.tsx` | `5.84` | `accent`, `studioBg`, `body`, `loop`, `surface`, `face`, `glbModel`, `factBig`, `factSmall`, `colours`, `dims`, `cutToClock`, `beatPeriod` |
| `signal-pulse.tsx` | `4.16` | `accent`, `studioBg`, `body`, `loop`, `surface`, `face`, `glbModel`, `bodyColor`, `loopColor`, `factBig`, `factSmall`, `dims` |
| `callout-lineup.tsx` | `6.12` | `productName`, `tagline`, `accent`, `studioBg`, `body`, `loop`, `surface`, `face`, `glbModel`, `factBig`, `factSmall`, `calloutTop`, `calloutBottom`, `colours`, `dims`, `cutToLineup` |
| `calm-endmark.tsx` | `2.04` | `productName`, `subline`, `accent`, `studioBg`, `body`, `loop`, `surface`, `face`, `settleDuration` |

## Checklist of common failures

- **Flat grey light body**: Raising `ambientLight` above `0.08` or using a uniform white env map flattens light polymer or aluminium into dull grey. Keep `ambientLight` around `0.04`, key light high (`2.85`), fill minimal (`0.05`), and preserve the deep dark negative-fill flags (`-95%`) and thin bright rim strips (`+12.8`) in the HDR environment map.
- **Floating face details on oblique turns**: Keep all face details strictly inside the flat front plateau (`z = +halfD`) using flush `polygonOffset` `DataTexture` meshes and embedded collars, and check a full 360° turn.
- **Wrong product silhouette or leftover recorder features**: Set `body`, `loop`, `surface`, `face` (`slot`, `dial`, `button`), and `parts` consistently in all seven templates so a lamp, camera, or bottle never inherits a lanyard loop, audio grille, or voice coil by mistake.
- **Unsupported characters on the battery cell label**: `cellSpec` and `cellVoltage` only draw `A-Z`, `0-9`, space, `.`, `-`, and `+`; replace `/` or `:` with spaces or `-`.
- **Background colour jump on cut to end mark**: Always keep `<Canvas gl={{ alpha: true }}>` transparent over the CSS `#F6F6F6` backdrop so Scenes 1–6 match the pure HTML/SVG `#F6F6F6` in Scene 7 cleanly.
- **Boundary frame rounding**: Always pass mid-frame times `(frame + 0.5) / 50` (e.g., `0.45`, `4.45`, `29.85`) to `plastic look --at`, and pass `--fps 50` to `plastic verify` and `plastic export`.

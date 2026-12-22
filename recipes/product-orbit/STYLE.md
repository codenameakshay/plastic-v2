# Product orbit launch film: house style

A 31-second, 50 fps industrial-design 3D product launch film set in endless near-white studio space (`#F6F6F6`). A sculpted asymmetric 3:4 pebble pocket recorder floats weightless through extreme macro curves with thin rim lighting and fine bead-blasted polymer grain, rapid beat-synced colourway swaps, a three-colour geometric flower orbit, an 8-layer single-axis mid-air exploded hardware reveal (gasket, fine-wound copper coil, magnet, detailed PCB, printed-label cell, CNC frame, micro-screws), a hinged open chassis ringed by a pulsing 12-dot clock, an acoustic dot-matrix signal beam passing through the body, hairline technical callouts, a three-colour family line-up, and a calm geometric closing mark.

Read `plastic docs editing-principles` first and lock your five glue lines (`work/glue.md`) before touching a template.

## Format

| Thing | Value |
|---|---|
| Default frame | `1920x1080` (16:9), `50` fps, `1550` frames (`31.00` s). |
| Vertical frame | Every template adapts automatically to `1080x1920` (9:16), pulling the camera back for horizontal fit and stacking the lineup lockup cleanly above the three units inside phone safe margins. |
| Timeline layout | One video track (`scenes`) with seven back-to-back `<code>` items (Six Three.js scenes + one pure HTML/SVG endmark) on exact 50 fps boundaries (`frame / 50`, exact `0.02 s` increments), zero overlap. |
| Export | H.264, `--size 1920x1080 --fps 50 --bitrate 12 --target-lufs -14 --limiter-ceiling-dbtp -1`, stereo 48 kHz. |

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
| Primary body (Bone) | `#F5F2EA` | Warm architectural bone polymer (`roughness: 0.36`, `clearcoat: 0.20`, tileable bead-blast micro-grain `bumpMap`). Lit faces reach luminous near-white while shaded sides drop to clear mid-grey via deep negative-fill studio flags. |
| Hero accent (Saffron) | `CONFIG.accent` (default `#E09F1F`) | Single vivid colour leading the eye: large lower-center concave anodized record button (`roughness: 0.21`, `metalness: 0.28`, `clearcoat: 0.78`), round OLED REC dot & progress arc, woven loop flecks, clock beat dot, signal pulse lead dots, callout anchors, battery label header, lineup hairline, and end-mark dot. Leave `colours[0].accent: ""` to inherit `CONFIG.accent` everywhere. |
| Family colourways | Deep Forest Green `#203A2F` + Coral `#E86B58`; Plum `#44263D` + Pale Blue `#8ABCE6` | Companion variants with matching braided woven side loops for match-cuts, 3-colour flower, 3D pinwheel, and family line-up. |
| Internal hardware | Matte silicone gasket `#1F2228`, 14-ring fine copper coil `#E6893B` + hollow chrome flange `#CFD4DE`, gunmetal magnet yoke `#1B1E25` + nickel neodymium magnet `#DCE2EC`, emerald-charcoal PCB with traces + QFN DSP + gold MEMS mics, aluminum pouch cell with printed `CONFIG` label + amber Kapton tape `#C97D1A`, hollowed CNC aluminum mid-frame `#C6CBD5`, stainless Torx micro-screws | Eight evenly spaced axial layers with zero surface collision or Z-fighting. |

## 3D lighting, geometry & GLB note

- **High-contrast HDR studio softbox rig**: Every 3D template builds a `128x64` `FloatType` equirectangular `DataTexture` with low base ambient (`0.10`), an overhead front-left softbox (`+7.4`), a razor-thin back-left rim strip (`+12.8`) plus secondary grazing rim (`+5.2`), and deep dark negative-fill studio flags (`-95%` right-front, `-80%` lower bounce). Keep `ambientLight` low (`0.04`) and fill light minimal (`0.05`) so the Bone shell reads near-pure white on the lit face, clear mid-grey on the shaded side, and carries a crisp bright rim along every curve.
- **Original pebble design language (`CONFIG.body`)**: Default `tall` is a ~3:4 pebble (`1.72 x 2.30 x 0.54`) with soft asymmetric G1 circular-arc corners (`radii: [0.58, 0.34, 0.58, 0.38]`), a flush slim speaker slot band across the top, a flush small round sapphire OLED screen in the upper middle, one large concave record button centered in the lower half, and a braided woven side lanyard loop anchored cleanly through a brushed-steel eyelet. Both `square` (`2.02 x 2.02`) and `round` (`2.12 x 2.12`) follow the exact same flush layout and asymmetric pebble language across all seven templates, including the closing mark.
- **Flush surface discipline**: All face elements stay strictly inside the flat front plateau (`z = +halfD`) with `polygonOffset` flush textures (speaker slot band and round OLED crystal) and embedded bases (button collar, lanyard eyelet, side switch, USB-C slot) so zero parts float, detach, or cast stray edges across a full 360° rotation.
- **Fine plastic grain**: A deterministic tileable bead-blasted polymer `DataTexture` (`bumpMap` with `RepeatWrapping` and `bumpScale: 0.0068`) gives tactile matte micro-grain in macro close-ups.
- **Custom GLB slot (`CONFIG.glbModel`)**: Every 3D template includes a `glbModel: ""` slot in `CONFIG`. Plastic's sandboxed code-graphics runtime blocks Three.js loaders (`GLTFLoader`), network fetches, and binary file parsing (`unsupported-import`). Use `body` and `dims` for procedural hardware until Plastic exposes a native GLB asset loader.

## Scene grammar (fractions of D = 31.00 s)

`structure.json` holds the same slots as data. At `D = 31.00 s` and `50 fps`, every join lands on an exact frame (`frame / 50`).

| # | Scene | From | To | Duration (s) | What happens | Template | Editing rules used |
|---|---|---|---|---|---|---|---|
| 1 | Macro orbit | `0.0000` | `0.1316` | `4.08` | Four beat-synced macro cuts: bone bevel glide with thin rim light & fine grain (`0.00–1.12`), centered lower concave saffron button macro (`1.12–1.88`), hero 3/4 profile showing top speaker slot, round screen, saffron button & woven loop (`1.88–2.96`), pull-back weightless spin landing on the `4.00 s` beat (`2.96–4.08`). | `macro-orbit.tsx` | 2 Beat sync, 4 Camera (pull back), 6 Speed ramps, 8 Colour, 10 Rhythm |
| 2 | Colour flower | `0.1316` | `0.2710` | `4.32` | `DUAL-TONE / DESIGN` (bottom-right): dynamic hero tilt + razor-sharp whip-spin (`0.00–0.84`), stacked 3-colour fan (`0.84–1.56`), 3 beat-locked colourway match-cuts: Bone+Saffron -> Forest+Coral -> Plum+Pale Blue (`1.56–2.64`), and 3-colour geometric flower with all three lower-center buttons kissing at center (`2.64–4.32`). | `colour-flower.tsx` | 2 Beat sync, 5 Match cuts, 6 Speed ramps, 8 Colour, 10 Rhythm, 11 Sound bridges |
| 3 | Exploded core | `0.2710` | `0.4142` | `4.44` | Single unit carries flower spin into diagonal push-in (`0.00–1.48`), then slides open along one Z axis into 8 evenly spaced layers — front shell, silicone acoustic gasket, 14-ring fine copper voice coil, neodymium magnet & yoke, detailed PCB (DSP, RF shield, gold MEMS mics, SMDs), brushed battery cell with printed `CONFIG` label, hollowed CNC mid-frame, rear shell + 8 stainless micro-screws (`COPPER COIL / 32-BIT CAPTURE`, bottom-left), closing briskly shut (`4.02–4.44`). | `exploded-core.tsx` | 1 Pacing, 2 Beat sync, 4 Camera (push in), 6 Speed ramps, 7 Motion design, 11 Sound bridges |
| 4 | Pinwheel & battery | `0.4142` | `0.6026` | `5.84` | Three colourways bloom into a 3D spinning pinwheel (`0.00–2.08`), cutting to the hero unit hinging open in mid-air while 12 orbital clock dots and a sweeping hand pulse on the 100 BPM beat (`UP TO 48 HRS / POCKET RECORDING`, bottom-right), snapping shut and lifting out (`5.29–5.84`). | `pinwheel-battery.tsx` | 2 Beat sync, 5 Match cuts, 6 Speed ramps, 8 Colour, 10 Rhythm, 11 Sound bridges |
| 5 | Signal pulse | `0.6026` | `0.7368` | `4.16` | Hero tumbles into crisp 3/4 profile (`UP TO 38dB / VOICE ISOLATION`, bottom-left). Pulsing dot-matrix rings stream in from the left and funnel into the device, exiting right as one straight clean dot beam with saffron lead pulses; whip-spins out (`3.72–4.16`). | `signal-pulse.tsx` | 2 Beat sync, 6 Speed ramps, 7 Motion design, 8 Colour, 11 Sound bridges |
| 6 | Callout & line-up | `0.7368` | `0.9342` | `6.12` | Precision hairline callouts (`TOP ARRAY MIC` on the top speaker band, `VOICE MIC` on the lower body, `4 MEMS MICS / STUDIO CLARITY` bottom-right) then brisk downward spin (`0.00–2.48`). Hard drop to the 3-colour family line-up (Bone+Saffron, Forest+Coral, Plum+Pale Blue) swooping onto the right stage over soft contact shadow with auto-fitted `PEBBLE ONE` + `POCKET VOICE STUDIO` on the left (`2.48–6.12`). | `callout-lineup.tsx` | 2 Beat sync, 4 Camera, 6 Speed ramps, 8 Colour, 9 Silence (breath before drop), 11 Sound bridges, 13 Hold |
| 7 | Calm end mark | `0.9342` | `1.0000` | `2.04` | Pure HTML/SVG cut on beat to seamless `#F6F6F6`: minimalist geometric mark built from the asymmetric pebble silhouette, top speaker slot, round screen, lower saffron button & side loop settles smoothly over `0.48 s` and holds dead calm. | `calm-endmark.tsx` | 7 Motion design (logo from pieces), 8 Colour, 9 Silence, 12 Callbacks, 13 Hold |

## Motion rules

- **Silky weightless easing**: Use quintic ease-out (`1 - (1 - u)^5`) for landings so fast impulses glide into a long, frictionless settle on the beat. Use cubic ease-in (`u^3`) on final 0.25–0.46 s whip-spins and launches so every cut starts with the momentum of the previous shot. Never use linear motion.
- **No static shots**: Every 3D shot keeps continuous subtle orbital drift or weightless hover (`Math.sin`), never sitting dead-still for more than ~0.4 s except the deliberate calm hold in Scene 7 (`29.44–31.00 s`).
- **Sharp fast spins (no stepped ghosts)**: Keep fast 3D whip-spins razor-sharp (never render 3–5 translucent ghost copies, which show up as stepped see-through doubles). If motion blur is ever desired on a fast 3D turn, use at least 12 micro-stepped samples or keep the turn sharp.
- **Close-up depth of field**: Apply subtle optical peripheral haze on extreme macro close-ups (`macro-orbit.tsx`, `exploded-core.tsx`), dropping to `0` on full-body shots.
- **SVG + R3F stability**: Always keep sibling `<svg>` overlays mounted next to `<Canvas>` across all frames of a graphic and toggle visibility via `opacity` and inner `<g>` children. Never conditionally mount/unmount a top-level `<svg>` sibling next to `<Canvas>` across frames.
- **SVG props**: Put `strokeWidth`, `strokeLinecap`, `strokeLinejoin`, and `textAnchor` inside `style={{ ... }}`.

## Sound map

100 BPM (`0.60 s` per beat = `30` frames at 50 fps), stereo 48 kHz, exported at `-14 LUFS`, true peak `<= -1.0 dBTP`. No voiceover.

1. **Tight electronic music bed**: Sparse ambient pulse (`0.00–4.00 s`), locking into a tight 100 BPM dry kick + offbeat rim-snap + 16th micro hi-hat + plucked minimal minor bass (`4.00–26.60 s`), with subtle stereo tech arps during flower & pinwheel, a clean `0.38 s` silence breath right before the family drop (`24.92–25.30 s`), a warm fading pad over the family hold (`25.32–28.60 s`), and a single glassy chime tail on the end mark (`28.96–30.95 s`). Layer with `plastic music upbeat --bpm 100 --volume 15` if stock audio is unavailable or rate-limited.
2. **Mechanical hardware SFX**: One sound per physical action — crisp micro-click on macro button cut (`1.12 s`) and colourway swaps (`5.64, 6.00, 6.36 s`), air whooshes panning across whip-spins (`4.70, 22.40, 24.86 s`), motorized servo slide + mechanical latch on the exploded core open (`9.88 s`) and snap-shut (`12.42–12.80 s`), lid hinge open (`14.92 s`) + 6 rhythmic clock ticks on the beat (`15.40–18.40 s`), stereo-panned acoustic dot ticks (`19.30–22.25 s`), callout micro-ticks (`23.22, 23.48 s`), and a tight sub-hit + settle clicks on the family lineup landing (`25.32 s`).

## Templates

Copy all seven files from `<project>/recipe/templates/` into `work/`, edit only the `CONFIG` block at the top of each file, and verify every template with `plastic code check work/<file> --width <W> --height <H> --fps 50 --duration <D> --sheet <png>` at both `1920x1080` and `1080x1920`.

| Template | Duration (s) | Key `CONFIG` fields |
|---|---|---|
| `macro-orbit.tsx` | `4.08` | `productName`, `accent`, `studioBg`, `body`, `glbModel`, `bodyColor`, `loopColor`, `dims`, `cuts` |
| `colour-flower.tsx` | `4.32` | `accent`, `studioBg`, `body`, `glbModel`, `factBig`, `factSmall`, `colours`, `dims`, `cuts` |
| `exploded-core.tsx` | `4.44` | `productName`, `cellSpec`, `accent`, `studioBg`, `body`, `glbModel`, `bodyColor`, `loopColor`, `factBig`, `factSmall`, `dims`, `explodeStart`, `closeStart` |
| `pinwheel-battery.tsx` | `5.84` | `accent`, `studioBg`, `body`, `glbModel`, `factBig`, `factSmall`, `colours`, `dims`, `cutToClock`, `beatPeriod` |
| `signal-pulse.tsx` | `4.16` | `accent`, `studioBg`, `body`, `glbModel`, `bodyColor`, `loopColor`, `factBig`, `factSmall`, `dims` |
| `callout-lineup.tsx` | `6.12` | `productName`, `tagline`, `accent`, `studioBg`, `body`, `glbModel`, `factBig`, `factSmall`, `calloutTop`, `calloutBottom`, `colours`, `dims`, `cutToLineup` |
| `calm-endmark.tsx` | `2.04` | `productName`, `subline`, `accent`, `studioBg`, `body`, `settleDuration` |

## Checklist of common failures

- **Flat grey light body**: Raising `ambientLight` above `0.08` or using a uniform white env map flattens the Bone shell into dull grey. Keep `ambientLight` around `0.04`, key light high (`2.85`), fill minimal (`0.05`), and preserve the deep dark negative-fill flags (`-95%`) and thin bright rim strips (`+12.8`) in the HDR environment map.
- **Floating face details on oblique turns**: Extruding screens or speaker holes out from the face causes floating slabs and dark lines when the object rotates. Keep all face details strictly inside the flat front plateau (`z = +halfD`) using flush `polygonOffset` `DataTexture` meshes and embedded collars, and check a full 360° turn every 10°.
- **Copper coil Z-fighting**: Never overlap a cylindrical copper band with a tapered housing lathe of similar radius. Model the winding as individual fine torus rings with strict radial clearance over an inner bobbin and hollow machined end-flanges, keeping the silicone gasket on its own axial station.
- **Stepped ghost trails on fast spins**: Never use 3–5 translucent ghost copies during whip-spins; keep fast turns sharp or use 12+ samples.
- **Background colour jump on cut to end mark**: Always keep `<Canvas gl={{ alpha: true }}>` transparent over the CSS `#F6F6F6` backdrop so Scenes 1–6 match the pure HTML/SVG `#F6F6F6` in Scene 7 cleanly.
- **Boundary frame rounding**: Always pass mid-frame times `(frame + 0.5) / 50` (e.g., `0.45`, `4.45`, `29.85`) to `plastic look --at`, and pass `--fps 50` to `plastic verify` and `plastic export`.

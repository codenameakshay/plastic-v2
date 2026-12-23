# Field notes scientific reel: house style

Read `plastic docs editing-principles` and `plastic docs design-taste` first. Lock your five glue lines in `work/glue.md` before cutting, write a data-check script that verifies every number from the raw file, and validate every chart palette with the bundled dataviz validator.

A 37-second living scientific notebook. Warm archival paper (`#FBF8F5`) carries large old-style serif headlines (`EB Garamond`) with the second line in italic cobalt (`CONFIG.accent`, default `#284B9A`), a simple geometric corner mark (never a busy botanical emblem), readable `FIG. XX` labels (`>= 1.65%` of frame height), a tall asymmetric 19th-century copperplate engraving whose active part moves during the scene, real data charts driven from `CONFIG` only, summary sheets on cool archival slate (`#EDF1F7`), a tilted pull-back wall of pages, and a calm end card framed upright by the opening engraving.

Every scene answers the question raised by the scene before it, and every number moves for a reason.

## How to build this argument from another data set

Start from your real data file, write a short verification script (`work/verify_data.py`), and edit only each template's `CONFIG` object so the 10 scenes form one chain of questions and answers:

1. **Opening question (`opening-plate.tsx`):** Name the subject, state the verified sample size (`n`), and pose the practical question an observer cares about (Old Faithful example: *How rangers know when it blows next*). Pair it with an asymmetric engraving whose active part moves live (`rise`, `drift`, or `pulse`) plus a preview scatter that glides into Scene 2.
2. **First pattern in the raw dots (`scatter-build.tsx`):** Show the clearest visual structure in the scatter (threshold, gap band `bandRange`, split line `splitX` + `splitLabel`, and `secondarySide`). State one plain verified count (Old Faithful: *Only 14 of 272 last 2.5 to 3.5 min*), then zoom into `highlightDot` for Scene 3.
3. **Group shares (`dot-zoom-pie.tsx`):** Open that dot into a proportional pie computed directly from `items` counts, showing exact shares, counts, and group averages (Old Faithful: *175 long -> 80 min wait; 97 short -> 55 min wait*).
4. **Physical mechanism (`anatomy-plate.tsx`):** Show the full half-frame cutaway or mechanism engraving with angular leader lines and live motion to explain *why* the split happens (Old Faithful: crooked pipe and side pockets draining shallow or deep).
5. **Prediction and error margin (`trend-regroup.tsx`):** Sweep the primary OLS line (`overallLine`, led by an amber comet dot), then reveal the `±bandHalf` error corridor (`bandLabel`, `bandLabelPos`) and plain input-to-output forecasts with small group `badge` drawings (Old Faithful: *2.0 min -> ~55 min; 4.5 min -> ~82 min; 92% within ±10 min*).
6. **Comparison without color (`colorblind-lines.tsx`):** Plot 2–4 real series across any number of x-steps (`xLabels`, `series` with `valDys`, `dash`, `shape`) where groups cross or diverge, then sweep a monochrome scanner across the chart to prove legibility in gray (Old Faithful: *After short* vs *After long* next 3 waits).
7. **Full system cycle (`cycle-dial.tsx`):** Walk through the real stages (`phases` with `start`, `end`, `tone`, `level`, `glow`, `active`) around a ticked dial with a `medallion` cutaway and tabular running counter reaching the measured mean (Old Faithful: *Fill -> Heat -> Erupt -> Rest*, 0.0 to 70.9 min). Note `"Schematic"` in the caption whenever phase shares are schematic.
8. **Working field sheets (`journal-plates.tsx`):** Drop two archival white sheets on `#EDF1F7`—a histogram + lookup table card and a forecast scatter + binned curve sheet—using `histBins`, `lookupRows`, `overallLine`, and `binnedCurve` (Old Faithful: *Pocket guide* and *Trailhead chart*).
9. **Pull back for scale (`plate-wall.tsx`):** Pull back and tilt `-7.8°` with `MotionBlur` across a 6×5 wall of 30 mini plates drawn directly from `CONFIG` data plus small `anatomyDrawing` and `cycleDrawing` sketches.
10. **Calm takeaway (`end-card.tsx`):** Return to warm paper with the corner mark, title, one-line verified takeaway, publication/data citation (never mix publication year with collection year), and the engraving placed upright (Old Faithful: *272 eruptions, r = 0.90, usually within ten minutes*).

## Drawings format (`CONFIG.illustration` and small path lists)

```js
// Shared format for CONFIG.illustration, groups[i].badge, cycle-dial medallion, and plate-wall cards:
{ viewBox: "0 0 360 560", ventY: 310, // ventY = horizon Y (main engraving only)
  washes:  [{ d, tone, op, part }],   // part: "ground" (static) or "plume"/"active" (animated)
  strokes: [{ d, w, tone, op, stage, len, part, h }], // stage 1..3 draw order; len = path length; h 0..1 delay
  dots:    [{ cx, cy, r, tone, op, part, h }] }       // medallion also uses part: "heat"|"fill"|"interior"
// Tones: "ink", "accent", "secondary", "mid", "light", "deep", "paper", "warm" (from CONFIG palette).
// Active-part motion: illustrationPivot: [x, y] (default [148, ventY]) and illustrationMotion:
// "rise" (default: grows up), "drift" (wind, clouds, water), or "pulse" (sun, heart, light).
// Badges, dial medallion (adds fillBounds, glowCenter), and wall card drawings use the same path lists.
// Local imports are disallowed (unsupported-import), so illustration stays inline in opening-plate,
// anatomy-plate, and end-card; verify equality with: node <project>/recipe/check-illustration.mjs work
```

## Placing scenes with `plastic source apply --eval`

```tsx
import { readFileSync } from "node:fs";
const clips = [["s01",0,3.8,"opening-plate.tsx"], /* ... all 10 scenes through 37.0 */];
export default (<timeline aspect="16:9"><track id="Scenes" kind="video">{clips.map(([id,s,e,f]) => (
  <code key={id} id={id} start={s} end={e}
    codeComposition={{ width: 1920, height: 1080, source: readFileSync(`work/${f}`, "utf8") }} />
))}</track></timeline>);
```

## Format

| Thing | Value |
|---|---|
| Frame | `1920x1080` (16:9) or `1080x1920` (9:16). Every template adapts cleanly (`isPortrait = height > width`). |
| Frame rate & count | `30 fps`, `1110 frames` (`37.000 s`). Every scene boundary falls on an exact `frame / 30` multiple. |
| Voice | None. Quiet, warm instrumental music paired with soft pen scratches, paper slides, subtle dial ticks, and iris breaths. |
| Export | H.264, `plastic export <project> final.mp4 --size <W>x<H> --fps 30 --bitrate 12 --target-lufs -14 --limiter-ceiling-dbtp -1`. |

## Type and colour

| Role | Font & weight | Size (% of frame height `H`) | Colour |
|---|---|---|---|
| Opening hero & end-card title | `EB Garamond` 400 | `22–31%` single-line or `22%` on two balanced lines (`layoutTitleLines`); end-card `25.5%` | Deep ink `#141D2E` |
| Scene headlines (line 1 upright / line 2 italic) | `EB Garamond` 400 / 400 italic | `10.6–12.6%` (`9.5–11.5%H` rendered) | Line 1 `#141D2E`; Line 2 `CONFIG.accent` (`#284B9A`) |
| Axis titles, ticks, series names, badges, counter | `Inter` 500–700 (`tabular-nums`) | Ticks & series `2.6–3.8%`, Counter `8.8%`, Badges `14.8%` of `U` | `#141D2E` / `CONFIG.accent` / `CONFIG.secondary` |
| White-card labels (S08), `FIG. XX` tags, citations | `IBM Plex Mono` / `Inter` | **Strict floor `>= 1.65%` of `H` rendered** (white-card CSS `>= 2.35%H` / `26 px` @ 1080p) | `CONFIG.accent` / muted ink |

Install required font weights before rendering:
```sh
plastic fonts install "EB Garamond" --styles 400,400italic,500,500italic,600,600italic
plastic fonts install "Inter" --styles 400,500,600,700
plastic fonts install "IBM Plex Mono" --styles 400,500,600
```

### Palette & Dataviz validation

- **Warm archival paper (`CONFIG.paper`):** `#FBF8F5` with an ultra-soft edge vignette. Never pure `#FFFFFF` except on floating print sheets in Scenes 8–9.
- **Cool archival plate & iris surface (`CONFIG.plateBg` / `CONFIG.irisBg`):** `#EDF1F7` / `#E5EAF7`.
- **Primary accent (`CONFIG.accent`):** `#284B9A` (cobalt engraving blue). All washes, cross-hatching tints, ticks, and borders derive dynamically from `CONFIG.accent`, `CONFIG.paper`, and `CONFIG.ink`.
- **Secondary & extra series (`CONFIG.secondary`, optional `tertiary`/`quaternary`):** `#B85A28` terracotta default (plus `#2A6F4E` / `#7B4F8A` when a line chart has 3–4 groups).
- **Warm highlight (`CONFIG.warmGlow`):** `#D98A2B` (amber comet dot on regression lines; warm energy/heat glow in engravings and dial medallions).
- **Palette check:** Run `node "${PLASTIC_SKILL_DIR:-$PLASTIC_HOME/skills/plastic}/design/dataviz/scripts/validate_palette.js" '#284B9A,#B85A28' --mode light` -> **PASS**. Always pair multi-group charts with distinct marker shapes (`circle`, `square`, `triangle`, `diamond`), dash patterns, and direct labels so every group stays clear without color.

## Scene grammar (fractions of length D = 37.0 s)

Keep ONE code graphic active per frame on the main `Scenes` video track. Cut cleanly on exact `frame / 30` boundaries.

| # | Job in the argument | From | To | Dur (s) | What happens & handoff (Old Faithful example) | Template | Editing rules used |
|---|---|---|---|---|---|---|---|
| S01 | Opening question | 0.000 | 0.103 | 3.80 | Title + italic question left; asymmetric engraving draws while its active part moves; mini scatter populates and glides into S02. *(Ex: Old Faithful geyser column + 272-eruption preview.)* | `opening-plate.tsx` | 4 Camera, 5 Match cut, 7 Change shape, 8 Colour |
| S02 | First pattern in the raw dots | 0.103 | 0.165 | 2.30 | Scatter settles; chrome, axes, optional `bandRange` + `splitX` reveal and color `secondarySide`; target ring pulses and zooms into `highlightDot`. *(Ex: 3 min split, only 14 in 2.5–3.5 min gap.)* | `scatter-build.tsx` | 4 Push in, 5 Match cut, 8 Colour |
| S03 | Group shares | 0.165 | 0.243 | 2.90 | Ringed dot opens into a proportional pie computed from `items` counts inside a turning tick dial; staggered group rows and overall average reveal; calm fade. *(Ex: 64% long / 36% short, 70.9 min mean.)* | `dot-zoom-pie.tsx` | 2 Beat sync, 7 Change shape, 13 Hold |
| S04 | Physical mechanism | 0.243 | 0.351 | 4.00 | Half-frame engraving draws static structure, then animates the active part (`rise`, `drift`, or `pulse`) with angular leader labels explaining why the groups differ. *(Ex: crooked pipe & side pockets.)* | `anatomy-plate.tsx` | 1 Pacing, 8 Colour, 13 Hold |
| S05 | Prediction & error margin | 0.351 | 0.486 | 5.00 | Hard cut. Neutral scatter draws `overallLine` led by an amber comet dot; swaps to reveal `±bandHalf` corridor, shaped/colored groups, small `badge` drawings, and concrete forecasts. *(Ex: r = 0.90, ±10 min band.)* | `trend-regroup.tsx` | 2 Beat sync, 5 Pin & swap, 8 Colour |
| S06 | Comparison without color | 0.486 | 0.595 | 4.00 | Hard cut. 2–4 series across `xLabels` draw in, gain dash + shape encoding and direct labels, and pass a vertical monochrome scanner; circular iris expands into S07. *(Ex: After short vs After long waits.)* | `colorblind-lines.tsx` | 5 Match cut, 8 Colour, 11 Sound bridge |
| S07 | System cycle | 0.595 | 0.730 | 5.00 | Warm paper opens from iris. Tabular counter runs `startValue -> endValue` across labeled `phases` around a live `medallion` cutaway; archival iris expands from the pointer into S08. *(Ex: Fill-Heat-Erupt-Rest, 70.9 min.)* | `cycle-dial.tsx` | 5 Match cut, 6 Slow down to read, 10 Rhythm |
| S08 | Working field sheets | 0.730 | 0.811 | 3.00 | Cool plate `#EDF1F7`. Left card (histogram + lookup table) and right card (forecast scatter + binned curve) drop and level with cobalt calipers below; every label `>= 1.65%H`. *(Ex: Pocket guide & Trailhead chart.)* | `journal-plates.tsx` | 2 Beat sync, 4 Pull-back prep, 7 Material |
| S09 | Pull back for scale | 0.811 | 0.886 | 2.80 | Camera pulls back and tilts `-7.8°` with `MotionBlur` (`samples={22}`, `shutter={95}`) across a 6×5 wall of 30 data-driven mini plates + small card drawings; warm-paper iris closes the wall. *(Ex: 30 Old Faithful plates.)* | `plate-wall.tsx` | 4 Pull back for scale, 9 Silence dip, 11 Sound bridge |
| S10 | Calm takeaway | 0.886 | 1.000 | 4.20 | Warm paper. Centered mark blossoms, title rises through baseline mask, takeaway and citation settle while upright engravings frame the title. *(Ex: Old Faithful, r = 0.90, within 10 min.)* | `end-card.tsx` | 12 Callback, 13 Hold the big word |

## Motion rules

- **Descender-safe baseline mask reveals:** Serif headlines rise from `translateY(118%)` to `0%` inside `overflow: hidden` with `paddingBottom: Math.ceil(fontSize * 0.30)` using quartic ease-out over `0.34–0.55 s`.
- **Vertical centering & background dot exclusion:** Center left-hand copy vertically on 16:9; in `dot-zoom-pie.tsx`, exclude faded scatter dots from the text column, top chrome, and bottom citation.
- **Living illustration:** Animate the active part (`part: "plume"` or `"active"`) via `illustrationMotion` (`rise`, `drift`, or `pulse`) around `illustrationPivot`.
- **MotionBlur only on fast moves:** S09 uses `<MotionBlur samples={22} shutter={95} />` while pulling back and switches to `samples={1} shutter={0}` once the closing iris starts.

## Sound map

- **Music bed (no voice):** Generate a quiet, warm chamber or felt-piano bed with `plastic music` (layered so it never sounds like one loop), or search `plastic stock --audio` as an alternative (Openverse may rate-limit with HTTP 429 without a key; fall back to `plastic music` or local synthesis). Align downbeats with scene entries (`0.0, 3.8, 6.1, 9.0, 13.0, 18.0, 22.0, 27.0, 30.0, 33.0 s`).
- **Pre-reveal breath (Rule 9):** Dip the music gently across `32.48–32.80 s` during S09's closing iris, then land a warm resolving chord at `33.00 s` as S10's mark blossoms, decaying to silence by `37.00 s`.
- **Foley (4 tactile jobs only):** Soft pen-on-paper scratches during drawing & trend sweeps, archival paper slides on cuts & sheet drops, delicate drafting ticks on locks & cycle beats, and airy iris breaths bridging circular wipes.
- **Loudness:** Export at `-14 LUFS`, true peak `<= -1.0 dBTP`.

## Common failures checklist

- **Editing outside `CONFIG`:** Every domain, tick, unit, group name, split, empty band, `secondarySide`, pie count, error band, label offset, series count, histogram bin, cycle phase, badge, dial medallion, and wall card drawing lives in `CONFIG`.
- **Drifted copies of `illustration`:** Run `node <project>/recipe/check-illustration.mjs work` after editing `opening-plate.tsx`, `anatomy-plate.tsx`, and `end-card.tsx`.
- **Timid type or clipped descenders:** Keep headlines `9.5–12%H`, chart labels `2.4–3.2%H`, scatter dots `r >= 6.3 px` @ 1080p, white-card labels `>= 1.65%H` rendered, and reveal mask padding `>= 0.30 * fontSize`.
- **Schematic vs measured clarity:** State `"Schematic"` in S07's caption whenever cycle phase shares are schematic rather than directly measured.
- **Unverified facts or misdated citations:** Always verify numbers from raw CSV/JSON and distinguish publication year from data-collection year.
- **SVG attribute & bounds bugs:** Put `strokeWidth`, `strokeLinecap`, `strokeLinejoin`, `strokeDasharray`, `strokeDashoffset`, and `textAnchor` inside `style={{}}`, with explicit numeric `<svg width height>` and padded `viewBox`.
- **Look vs export mismatch:** Compare `plastic look --at` using mid-frame times `(frame + 0.5) / 30` against exported frames at 10+ timestamps.

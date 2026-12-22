# Field notes scientific reel: house style

Read `plastic docs editing-principles` and `plastic docs design-taste` first. Lock your five glue lines in `work/glue.md` before cutting, write a data-check script that verifies every number from the raw file, and validate every chart palette with the bundled dataviz validator.

A 37-second living scientific notebook. Warm archival paper (`#FBF8F5`) carries large old-style serif headlines (`EB Garamond`) with the second line in italic cobalt (`CONFIG.accent`, default `#284B9A`), a simple geometric corner mark (three rising lines + drop, never a busy botanical emblem), readable `FIG. XX` labels (`>= 1.65%` of frame height), a tall asymmetric 19th-century copperplate engraving whose active element animates during the scene, real data charts driven from `CONFIG` arrays, forecast sheets on cool archival slate (`#EDF1F7`), a tilted pull-back wall of pages, and a calm end card framed upright by the opening engraving.

Every scene answers the question raised by the scene before it, and every number moves for a reason.

## How to build this argument from another data set

Never copy the example phrasing or force an unrelated phenomenon into a geyser metaphor. Start from your real data file, write a short verification script (`verify_data.py`), and map your topic onto this 10-scene chain of questions and answers:

1. **Opening question (`opening-plate.tsx`):** Name the subject, state the exact sample size (`n`), and pose the practical question a field observer cares about (for Old Faithful: *How rangers know when it blows next*). Pair it with an asymmetric fine-line engraving of the physical system whose key moving feature animates live (water column rising, wave cresting, pulse traveling), plus a preview scatter that zooms directly into Scene 2.
2. **First pattern in the raw dots (`scatter-build.tsx`):** Answer Scene 1 with the most obvious visual structure in the raw scatter (clusters, gap, threshold, or ceiling). State one plain verified count (e.g., *Only 14 of 272 last 2.5 to 3.5 min*). Zoom into one representative dot to set up Scene 3.
3. **How big are the groups? (`dot-zoom-pie.tsx`):** Open that dot into a proportional split pie showing the exact shares and group averages. Every viewer must understand it in under four seconds—skip obscure record IDs unless they carry the story.
4. **Why does the system behave that way? (`anatomy-plate.tsx`):** Show the full half-frame cross-section or mechanism engraving with angular leader lines and live motion (e.g., crooked pipe & side pockets draining shallow or deep) to explain *why* the two groups exist.
5. **Turn the pattern into a prediction (`trend-regroup.tsx`):** Draw the primary relationship (`r` and OLS line with an amber comet dot), then reveal the error corridor (`±error` band) and two concrete plain-English predictions taken straight from the data (input -> expected output + how far off it can be, e.g. *2.0 min blast -> Expect ~55 min; 4.5 min blast -> Expect ~82 min; 92% within ±10 min*). If a sub-group analysis cannot be understood in four seconds, replace it with the plain prediction and error margin.
6. **What happens next—and does it work without color? (`colorblind-lines.tsx`):** Plot a real sequential or comparative behavior of your subject (e.g., average next 3 waits after a short vs long blast) where two series cross or diverge meaningfully. Add redundant dash patterns, distinct shapes (square vs triangle), and direct end labels, then sweep a vertical monochrome scanner across the chart to prove both paths stay legible in gray.
7. **Walk through one full cycle (`cycle-dial.tsx`):** Show the real physical stages of your subject (e.g., *Fill -> Heat -> Erupt -> Rest*) around a ticked cycle dial with a central animated cutaway and a tabular running counter reaching the dataset's true mean cycle. Never reuse a planet/orbit metaphor for a non-astronomical topic.
8. **Turn the log into working sheets (`journal-plates.tsx`):** Present two clean archival sheets on `#EDF1F7` that belong to your domain (e.g., a pocket histogram + lookup card alongside a trailhead forecast chart)—never reuse journal column widths like `89 mm / 183 mm` unless your topic is print layout.
9. **Pull back for scale (`plate-wall.tsx`):** Pull back and tilt `-7.8°` with `MotionBlur` across a 6×5 wall of mini plates summarizing your dataset's own charts and engraving.
10. **Calm takeaway (`end-card.tsx`):** Return to warm paper with the corner mark, title, one-line verified takeaway (correlation + accuracy), real publication/source credit (never confuse publication year with collection year), and the engraving placed **upright** (once, or framing left and right vertically—never rotated sideways into a butterfly).

## Format

| Thing | Value |
|---|---|
| Frame | `1920x1080` (16:9) or `1080x1920` (9:16). Every template adapts cleanly to both shapes (`isPortrait = height > width`). |
| Frame rate & count | `30 fps`, `1110 frames` (`37.000 s`). Every scene boundary falls on an exact `frame / 30` multiple. |
| Voice | None. Quiet, warm instrumental music paired with soft pen scratches, paper slides, subtle dial ticks, and iris breaths. |
| Export | H.264, `plastic export <project> final.mp4 --size <W>x<H> --fps 30 --bitrate 12 --target-lufs -14 --limiter-ceiling-dbtp -1`. |

## Type and colour

| Role | Font & weight | Size (% of frame height `H`) | Colour |
|---|---|---|---|
| Opening hero title & end-card title | `EB Garamond` 400 | `22–31%` single-line (e.g., 3-letter title) or `22%` on two balanced lines (`layoutTitleLines`) up to the drawing; end-card `25.5%` (rendered ~`18.4%H`) | Deep ink `#141D2E` |
| Scene headlines (line 1 upright / line 2 italic) | `EB Garamond` 400 / 400 italic | `10.6–12.6%` (`9.5–11.5%H` rendered, matching reference within 10%) | Line 1 `#141D2E`; Line 2 `CONFIG.accent` (`#284B9A`) |
| Axis titles, ticks, series names, badges, counter | `Inter` 500–700 (`tabular-nums`) | Ticks & series `2.6–3.8%` (`2.2–3.2%H` rendered), Counter `8.8%` (`~6.8%H` rendered), Badges `14.8%` of `U` | `#141D2E` / `CONFIG.accent` / `CONFIG.secondary` |
| White-card labels (S08), `FIG. XX` tags, citations | `IBM Plex Mono` / `Inter` | **Strict floor `>= 1.65%` of `H` rendered** (white-card CSS `>= 2.35%H` / `26 px` @ 1080p; show fewer rows/ticks rather than shrinking) | `CONFIG.accent` / muted ink |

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
- **Secondary contrasting series (`CONFIG.secondary`):** `#B85A28` (warm terracotta).
- **Warm highlight & heat (`CONFIG.warmGlow`):** `#D98A2B` (amber comet dot tracing regression lines; deep thermal heat below the geyser chamber).
- **Palette check:** Run `node "$PLASTIC_SKILL_DIR/design/dataviz/scripts/validate_palette.js" '#284B9A,#B85A28' --mode light` -> **PASS**. Pair every multi-group chart with distinct marker shapes (`circle`, `square`, `triangle`), dash patterns, and direct labels so every group reads cleanly without color.

## Scene grammar (fractions of length D = 37.0 s)

Keep ONE code graphic active per frame on the main `Scenes` video track. Cut cleanly on exact `frame / 30` boundaries.

| # | Scene | From | To | Dur (s) | What & handoff | Template | Editing rules used |
|---|---|---|---|---|---|---|---|
| S01 | Opening plate | 0.000 | 0.103 | 3.80 | Serif title + italic cobalt question left; tall asymmetric 19th-century engraving draws in while its active column rises from the cone; bottom-right mini scatter populates and glides seamlessly into S02. | `opening-plate.tsx` | 4 Camera, 5 Match cut, 7 Change shape, 8 Colour |
| S02 | Cluster split | 0.103 | 0.165 | 2.30 | Full scatter settles in place; corner mark, `FIG. 02`, axes, gap band, and headline reveal (`Short or long. / Few in between.`); terracotta ring pulses and camera zooms straight into the ringed dot for S03. | `scatter-build.tsx` | 4 Push in, 5 Match cut, 8 Colour |
| S03 | Group shares | 0.165 | 0.243 | 2.90 | Ringed dot opens into a proportional cobalt/terracotta pie (64% long / 36% short) inside a turning radial tick dial; two staggered rows give group counts and mean waits; calm fade to paper. | `dot-zoom-pie.tsx` | 2 Beat sync, 7 Change shape, 13 Hold |
| S04 | Mechanism plate | 0.243 | 0.351 | 4.00 | Half-frame tall copperplate cross-section draws strata, stones, crooked pipe, staggered side pockets, chamber & heat below, then the ragged water column rises and breaks into wind-drifted spray with leader labels. | `anatomy-plate.tsx` | 1 Pacing, 8 Colour, 13 Hold |
| S05 | Prediction & error | 0.351 | 0.486 | 5.00 | Hard cut. Neutral scatter draws the main OLS line (`r = 0.90`) led by an amber comet dot; swaps to reveal the `±10 min` forecast band, colored/shaped clusters, and two plain ranger forecasts (`2.0 min -> ~55 min`, `4.5 min -> ~82 min`, 92% within `±10 min`). | `trend-regroup.tsx` | 2 Beat sync, 5 Pin & swap, 8 Colour |
| S06 | Monochrome proof | 0.486 | 0.595 | 4.00 | Hard cut. Two real crossing sequences (`After short` vs `After long` average next 3 waits) draw in, gain dashed/dotted strokes + square/triangle markers + end labels, and pass a live vertical monochrome scanner sweep; circular iris expands into S07. | `colorblind-lines.tsx` | 5 Match cut, 8 Colour, 11 Sound bridge |
| S07 | Physical cycle | 0.595 | 0.730 | 5.00 | Warm paper opens from iris. Tabular counter runs `0.0 -> 70.9 min` across four labeled cycle stages (`Fill -> Heat -> Erupt -> Rest`) around a live animated geyser cutaway medallion, with `"Schematic"` noted in the caption beside measured means; cool archival iris expands from the dial pointer into S08. | `cycle-dial.tsx` | 5 Match cut, 6 Slow down to read, 10 Rhythm |
| S08 | Forecast sheets | 0.730 | 0.811 | 3.00 | Cool plate background `#EDF1F7`. Italic cobalt `From record to forecast.`; pocket card (bimodal histogram + 3-row ranger lookup table) and trailhead chart (OLS scatter + binned curve) drop and level with cobalt calipers below; every in-card label renders `>= 1.6%H`. | `journal-plates.tsx` | 2 Beat sync, 4 Pull-back prep, 7 Material |
| S09 | Plate wall | 0.811 | 0.886 | 2.80 | Camera pulls smoothly back and tilts `-7.8°` with `MotionBlur` (`samples={22}`, `shutter={95}`) across a 6×5 wall of 30 data-driven domain plates (every mini scatter, histogram, 64/36 pie, crossing-line chart, and cycle dial computed directly from `CONFIG`); music dips as a warm-paper iris with cobalt border expands from center. | `plate-wall.tsx` | 4 Pull back for scale, 9 Silence dip, 11 Sound bridge |
| S10 | Calm end card | 0.886 | 1.000 | 4.20 | Warm paper. Centered three-line mark blossoms, title rises through baseline mask, takeaway (`r = 0.90`, `usually within ten minutes`), source credit, and footer settle while upright rising geyser columns frame the title vertically. | `end-card.tsx` | 12 Callback, 13 Hold the big word |

## Motion rules

- **Descender-safe baseline mask reveals:** Every serif headline rises vertically from `translateY(118%)` to `0%` inside an `overflow: hidden` wrapper with `paddingBottom: Math.ceil(fontSize * 0.30)` (and compensating negative `marginBottom`) so descenders (`g`, `p`, `q`, `y`) are never clipped, using quartic ease-out (`1 - (1 - u)^4`) over `0.34–0.55 s`.
- **Vertical centering & clean background exclusion:** Center left-hand headline/data blocks vertically on the frame (`top: '50%', transform: 'translateY(-50%)'`) on 16:9 so the bottom third is never empty. In `dot-zoom-pie.tsx`, exclude background scatter dots from the text column, top chrome, and bottom citation zone.
- **Living illustration:** Animate the engraving's active physical element (`plumeRise` scale + stroke draw + spray droplet shimmer) so the subject behaves like its real self rather than a static sticker.
- **Data motion with purpose:** Scatter points (`r >= 6.3 px` @ 1080p) build cleanly (`easeOut3`), regression lines sweep left-to-right with an amber comet dot (`easeInOut3`), the proportional pie opens with gentle `easeOutBack`, and the cycle counter runs continuously with synchronized cutaway physics.
- **MotionBlur only on fast camera moves:** S09's full-frame wall pull-back uses `<MotionBlur samples={22} shutter={95} />` while moving and switches to `samples={1} shutter={0}` once the closing iris starts.

## Sound map

- **Music bed (no voice):** Quiet, warm felt-piano or chamber instrumental bed (`plastic music`, `plastic stock --audio`, or clean multi-voice felt synthesis layered so it never sounds like a single loop). Align downbeats with scene entries (`0.0, 3.8, 6.1, 9.0, 13.0, 18.0, 22.0, 27.0, 30.0, 33.0 s`).
- **Pre-reveal breath (Rule 9):** Drop the music gently between `32.35 s` and `32.98 s` as the closing warm-paper iris expands, then land a warm resolving chord at `33.00 s` decaying to silence by `37.00 s`.
- **Foley (4 tactile jobs only):** Soft pen-on-paper scratches during drawing & trend sweeps, archival paper slides on page cuts & sheet drops, delicate drafting ticks on locks & cycle beats, and warm airy iris breaths bridging circular wipes.
- **Loudness:** Export at `-14 LUFS`, true peak `<= -1.0 dBTP`.

## Common failures checklist

- **Reference phrasing or borrowed metaphors:** Never reuse `Draw the anatomy`, `One trend falls / Three rise`, `Take away color / Keep both paths`, `Fit the page`, `89 mm / 183 mm`, or a planet orbit for a non-space subject.
- **Timid type, quiet charts, or clipped descenders:** Match headline height to `9.5–12%H` (two lines on multi-word opening titles when bigger), chart labels to `2.4–3.2%H`, scatter dots `r >= 6.3 px` at 1080p, white-card labels strictly `>= 1.6%H` rendered (drop rows/ticks if crowded), and give every reveal mask `>= 0.30 * fontSize` bottom descender clearance.
- **Schematic vs measured clarity:** Whenever phase durations on the cycle dial (`Fill`, `Heat`, `Rest`) are schematic rather than directly measured, state `"Schematic"` in the caption next to the measured means.
- **Loose sketches on the plate wall:** Draw every mini chart on `plate-wall.tsx` directly from the verified `CONFIG` arrays and share fractions (exact pie wedge angle, real histogram bins, real scatter points, real crossing lines)—never hardcode approximate shapes.
- **Background dots colliding with text:** In `dot-zoom-pie.tsx`, clip/exclude faded scatter dots from the headline column, top chrome, and bottom citation line.
- **Static or symmetric engravings / sideways butterfly mirrors:** Keep scientific engravings asymmetric and proportional to the real object, animate the active physical element, and keep the end-card illustration upright.
- **Unverified facts or misdated citations:** Always run a verification script against the raw CSV/JSON and distinguish publication year from data-collection year.
- **SVG attribute & bounds bugs:** Keep `strokeWidth`, `strokeLinecap`, `strokeLinejoin`, `strokeDasharray`, `strokeDashoffset`, and `textAnchor` inside `style={{}}`, and give every `<svg>` explicit numeric `width`, `height`, and padded `viewBox`.
- **Look vs export mismatch:** Compare `plastic look --at` using mid-frame times `(frame + 0.5) / 30` against exported frames at 10+ timestamps.

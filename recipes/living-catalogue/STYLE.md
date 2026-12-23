# Living catalogue: house style

Read `plastic docs editing-principles` first and lock the five lines in `work/glue.md` before cutting.

A 38 to 40 s shop-window brand film built from flat colour fields, warm editorial typography, bright sunlit interiors, and oversized cut-out objects that break their frames and feel alive. A tight four-colour palette and one geometric brand mark (read from `CONFIG.mark`) carry the thread from an inline opening glyph to a sculptural frame, a light-casting emitter, and the closing iris mask over a sunlit room.

## Format

| Thing | Value |
|---|---|
| Frame | `1920x1080` (16:9) or `1080x1920` (9:16). All 10 templates adapt cleanly to both shapes. |
| Frame rate & length | `24 fps`, `38 to 40 s` (`954 frames` = `39.750 s` default). |
| Cuts | Frame-exact `frame / 24` boundaries (full precision or 9+ decimals so items never overlap or leave 1 µs gaps). |
| Export | H.264, `--fps 24 --bitrate 12 --target-lufs -14 --limiter-ceiling-dbtp -1`, stereo 48 kHz. |

## Type, colour, and brand mark

| Role | Font | Size (% of frame height at 16:9) | Colour |
|---|---|---|---|
| Sentences, labels, room capitals, product headlines, UI | `DM Sans` 400, 500, 600, 700 | Sentence 11.2%, split/beam 4.0%, tabletop headline 4.4%, panel labels 3.2%, room capitals 6.8% (`+0.24em` tracking), product headlines 8.0% bold uppercase | High-contrast pair from `CONFIG.palette` (`paper` on `primary`/`deep`, `primary` on `paper`/`warm`, `#FFFFFF` on rooms) |
| Stressed display words & brand wordmark | `Cormorant Garamond` 400, 500, 600 | Swatch word (`pigment.`) 21.5%, mark-form word (`WHOLE`) 21.5%, end-card wordmark 11.2% uppercase (`+0.06em` tracking) | `CONFIG.palette.primary` on `paper`, `CONFIG.palette.paper` on `primary` |

Install both families before rendering:
```sh
plastic fonts install "DM Sans" --styles 400,500,600,700
plastic fonts install "Cormorant Garamond" --styles 400,500,600,700
```

### Four-colour palette contract (`CONFIG.palette`)

Every colour field, derived plaster wall, paperboard box face, and swatch tie-in comes from one four-key object inside each template's `CONFIG`:
- `primary` (default `#183B7A`, deep cobalt): hero brand ground (opening sentence, panel 3, brand mark frame, light-beam ground, product page 2, closing iris & end card).
- `paper` (default `#F4F3EF`, chalk white): crisp paper ground (split right half, panel 2, swatch canvas, mark-form canvas, shadow ground, product page 1, closing mark & type).
- `deep` (default `#B84426`, kiln brick): grounded contrast accent (split line, panel 1, tabletop underline, shadow mark, product page 1 CTA & mark badge).
- `warm` (default `#E8B030`, ochre yellow): luminous highlight accent (opening inline mark & burst, panel 4, sunlight beam, product page 1 corner arc, product page 2 CTA).

All sunlit wall gradients (`daylight-box.tsx`) and subtle mid-tones derive via `color-mix(in srgb, ...)` from `CONFIG.palette`.

### Brand mark contract (`CONFIG.mark`)

Every template that shows the brand mark (`inline-sentence.tsx`, `mark-form.tsx`, `light-beam.tsx`, `product-pages.tsx`, `vase-landing-endcard.tsx`) reads its SVG silhouette directly from `CONFIG.mark` in a normalized `0 0 100 100` viewBox (`path`, plus `irisPath` for the closing room aperture). The default Marrow mark is a split joinery ring (thick ring with a bottom mortise gap); swap `CONFIG.mark` to give any brand its own geometric motif.

## Pictures: real Pexels stock only

Real Pexels photographs only via `plastic stock` — never AI-generated images or 3D renders, and zero third-party logos or watermarks. Verify each source page before use.
- **Objects (at least 10 distinct cut-out items)**: lamps, pitchers, vases, chairs, bowls, tables on clean studio backgrounds. No writing on objects, unless you can read it and it fits. Cut each onto transparency with `plastic media cutout <project> <media> --subject object -o cut-<name>.png`, trim transparent padding tightly, inspect every cutout on a checkerboard sheet, and add as `cut-<name>`.
- **Bright inline objects**: pick three bright, simple silhouettes for Scene 01 (`obj1`, `obj2`, `obj3`) sized to full text line height (`~1.15x` font size) so every item reads cleanly against the `primary` field.
- **Oversized edge-breaking objects**: scale hero objects boldly (25–40% larger than conservative bounds) so at least four break past their panel, mark, or curved arc borders while turning, floating, and settling gently.
- **Words fit the object in their panel**: every panel label in Scene 03 must match the actual object shown in that panel (e.g. a lamp under "rewiring", a brass piece under "old brass", a wooden table under "oiling walnut", a chair under "built to stay.").
- **The landing object touches a surface**: in Scene 10, the hero vessel must land physically on an open table or shelf surface at a believable room scale (not higher than 14% of frame height, matching nearby furniture proportions) with a tight contact shadow and room-matched light—never hovering in front of a sofa or wall.
- **Interior rooms (3 bright sunlit wide photos)**: two sunlit rooms for Scene 08 (`room1`, `room2`) and one bright sunlit living room with an open coffee table for Scene 10 (`room`). Apply the exact same `CONFIG.roomGrade`, drifting window-light sweep, and a soft centered darkening scrim behind all room capitals so white type stays readable even across bright windows. Save every credit line in `work/credits.txt`.

## Scene grammar (fractions of film length D = 39.75 s)

| # | From | To | Dur (s) | Visual & Transition | Template | Editing rules used |
|---|---:|---:|---:|---|---|---|
| S01 | 0.000 | 0.115 | 4.583 | Full `primary` field; warm sans sentence with `CONFIG.mark` glyph and three bright line-height cut-out objects popping in on voice; sweeps left with `MotionBlur`. | `inline-sentence.tsx` | 2 Beat sync, 5 Match cuts, 8 Colour, 10 Rhythm |
| S02 | 0.115 | 0.179 | 2.542 | 50/50 `primary`/`paper` split pushes in from right; centered inverted card draws continuous `deep` line across seam; `deep` shutter peeks on right. | `split-canvas.tsx` | 2 Beat sync, 4 Camera, 8 Colour |
| S03 | 0.179 | 0.268 | 3.542 | Four panels (`deep`, `paper`, `primary`, `warm`) open right-to-left (2x2 grid in 9:16); oversized cut-out objects drop, turn, float, and break across panel seams; sweeps left with `MotionBlur`. | `panel-reveal.tsx` | 1 Pacing, 2 Beat sync, 6 Speed ramps, 10 Rhythm |
| S04 | 0.268 | 0.301 | 1.292 | `paper` canvas; 11 numbered pigment sheets fan diagonally upward-right; top-left serif stressed word cycles 5 hues onto `primary`; sheets collapse into one `primary` square. | `swatch-fan.tsx` | 2 Beat sync, 7 Motion design, 8 Colour, 13 Hold a shot |
| S05 | 0.301 | 0.345 | 1.750 | Collapsed `primary` square morphs into `CONFIG.mark`; two oversized sculptural vessels turn and break past the mark edge over giant serif word; mark shrinks to tiny centered emblem. | `mark-form.tsx` | 5 Match cuts, 7 Motion design, 13 Hold a shot |
| S06 | 0.345 | 0.420 | 3.000 | Tiny centered `CONFIG.mark` holds on `paper`; snaps to `primary` ground with `warm` sunlight beam pouring from the mark; snaps back to `paper` with `primary` shadow beam + `&` inside `deep` mark; wipes up into daylight. | `light-beam.tsx` | 5 Match cuts, 7 Motion design, 8 Colour, 9 Silence |
| S07 | 0.420 | 0.589 | 6.708 | Sunlit plaster wall with drifting dappled leaf shadows; 5 large shadow-grounded objects on shelf under brand headline + hand-drawn underline; objects lift and leap into an open 3D paperboard box; foreground blurred leaf sweeps across as flaps fold shut; closed 3D paperboard box turns gently. | `daylight-box.tsx` | 1 Pacing, 4 Camera, 6 Speed ramps, 7 Motion design, 11 Sound bridges |
| S08 | 0.589 | 0.683 | 3.750 | Two bright sunlit real rooms pushing in slowly with drifting window light and uniform `roomGrade` behind wide-tracked white capitals; smooth feathered `paper` quarter-circle sweeps upward-left from bottom-right. | `room-showcase.tsx` | 2 Beat sync, 4 Camera, 5 Match cuts, 10 Rhythm |
| S09 | 0.683 | 0.802 | 4.708 | Two curved-arc product pages (Page 1 `paper`+`warm` arc, Page 2 `primary`+`paper` arc) with `CONFIG.mark` badge, swatch click pulse, CTA pill, pager & oversized hero objects crossing the arc edge; smooth feathered radial wipe between pages; vertical `MotionBlur` whip-down exit. | `product-pages.tsx` | 2 Beat sync, 3 Product demos, 5 Match cuts, 6 Speed ramps, 8 Colour |
| S10–S11 | 0.802 | 1.000 | 7.875 | Match-cut Page 2 hero vessel tumbles into bright sunlit room (same `roomGrade` + moving sunlight) as camera pulls back; lands softly on coffee table; `primary` iris in `CONFIG.mark` silhouette closes around the room and solidifies into the `paper` mark beside serif wordmark and tagline. | `vase-landing-endcard.tsx` | 4 Camera, 5 Match cuts, 6 Speed ramps, 7 Motion design, 9 Silence, 12 Callbacks, 13 Hold a shot |

## Motion rules

- **Curves**: Never use linear easing. Use cubic ease-out (`1 - (1 - u)^3`) for entrances, `easeInOutCubic` for curved wipes and iris closes, subtle back-out overshoot (`c1 = 1.25–1.45`) on drops and inline pops, and cubic ease-in (`u^3`) on linear whips (Rule 6).
- **Smooth curved wipes (zero stair-stepping)**: Fast circular wipes (`room-showcase.tsx`, `product-pages.tsx`) pair `easeInOutCubic` with a velocity-matched radial-gradient feather (`~18% H * sin(p * pi)`) and `MotionBlur` `samples={28..32}, shutter={90..120}` so curved transitions never show concentric stair-step rings.
- **MotionBlur**: Keep `samples={1}, shutter={0}` on calm holds so type stays razor-sharp and exports stay fast; enable `samples={14..28}` only during fast moves.
- **No static half-seconds**: Every held shot stays alive — drifting sunlight shafts and slow push-ins (`1.00 -> 1.075`) on rooms, drifting leaf shadows on plaster, continuous subtle turn/float on panel and product objects, and slow 3D paperboard box rotation — reserving complete stillness for the closing wordmark hold (`S11`).
- **Auto-fitting names**: Headlines, swatch words, box fronts, and the closing wordmark scale dynamically to character count so 3-letter names (`SOL`) and 14-letter names (`Quillhaven Co.`) never clip at 16:9 or 9:16.

## Sound map

- **Narration**: Warm, unhurried ElevenLabs voice (`--speed 0.90–0.96 --stability 0.55 --style 0.15`), 70–85 original words (~480–650 chars, staying under 900 chars) across 10 natural takes synced to scene beats. Read exact word onsets from `transcript.json`.
- **Music bed**: Warm acoustic/editorial marimba and electric-piano groove (start with `plastic music <project> calm` layered with a warm harmonic groove, or try `plastic stock "warm acoustic minimal instrumental" --audio --category music` as an alternative), ducked `-10 to -12 dB` under speech, dropping cleanly to silence for `~0.55 s` (`35.02–35.58 s`) right before the closing mark reveal (Rule 9), resolving on a warm chord at `35.65 s` and fading gently over the last `1.5 s`.
- **Tactile SFX**: Soft paper sweeps (`sfx_paper`) on panel opens, swatch fan, and paperboard box close; soft air whooshes (`sfx_whoosh`) on wipes and whip-down; muted ceramic pops (`sfx_pop`) on drops and landings; crisp clicks (`sfx_click`) on light flips and swatch selection; warm chime (`sfx_chime`) on final mark lock.
- **Master**: Export with `--target-lufs -14 --limiter-ceiling-dbtp -1`.

## Templates

Copy templates from `<project>/recipe/templates/` into `work/`, edit only each file's `CONFIG` block, and verify with:
```sh
plastic code check work/<file>.tsx --width 1920 --height 1080 --fps 24 --duration <D> --sheet work/<name>.jpg
```

| Template | Key `CONFIG` fields | Bound `assets` |
|---|---|---|
| `inline-sentence.tsx` | `palette`, `mark`, `tokens`, `lineBreaksWide`, `lineBreaksTall`, `exitStart`, `exitEnd` | `obj1`, `obj2`, `obj3` |
| `split-canvas.tsx` | `palette`, `leftWords`, `rightWords`, `enterDur`, `lineStart`, `lineEnd`, `exitStart`, `exitEnd` | none |
| `panel-reveal.tsx` | `palette`, `panels` (`bgKey`, `textKey`, `label`, `openAt`, `objAt`, `asset`, `objScale`, `xBreakFrac`, `baseTilt`, `spinRate`, `filter`), `exitStart`, `exitEnd` | `p1`, `p2`, `p3`, `p4` |
| `swatch-fan.tsx` | `palette`, `leadText`, `heroWord`, `swatches`, `fanStart`, `fanDur`, `collapseStart`, `collapseEnd` | none |
| `mark-form.tsx` | `palette`, `mark`, `leadText`, `heroWord`, `morphDur`, `swapAt`, `shrinkStart`, `shrinkEnd` | `form1`, `form2` |
| `light-beam.tsx` | `palette`, `mark`, `bridgeSymbol`, `leftBeforeBeam`, `lightWords`, `rightWord`, `rightWordAt`, `beamFlipAt`, `shadowFlipAt`, `wipeStart`, `wipeEnd` | none |
| `daylight-box.tsx` | `palette`, `brandName`, `headlineLine1`, `highlightWord`, `highlightAt`, `underlineAt`, `objects`, `liftStart`, `boxEnterAt`, `packStart`, `packEnd`, `closeStart`, `leafSwipeStart`, `leafSwipeEnd`, `spinExitStart` | `obj1`, `obj2`, `obj3`, `obj4`, `obj5` |
| `room-showcase.tsx` | `palette`, `roomGrade`, `room1Words`, `room2Words`, `swapAt`, `wipeStart`, `wipeEnd` | `room1`, `room2` |
| `product-pages.tsx` | `palette`, `mark`, `page1`, `page2`, `clickSwatchAt`, `wipeStart`, `wipeEnd`, `whipOutStart`, `whipOutEnd` | `prod1`, `prod2` |
| `vase-landing-endcard.tsx` | `palette`, `mark`, `brandName`, `tagline`, `roomGrade`, `tableXFrac`, `tableYFrac`, `heroFilter`, `landAt`, `markCloseStart`, `markCloseEnd`, `wordRevealStart`, `wordRevealDur`, `taglineAt` | `room`, `heroObj` |

## Common failures checklist

- **Hardcoded colours, marks, or brand strings**: Test every template with `Quillhaven` + `#E4572E`, a 3-letter brand (`SOL`), and `1080x1920` portrait. Zero legacy hexes or brand strings may remain outside `CONFIG`.
- **Stair-stepping on curved wipes**: Keep the velocity-matched radial feather and `samples={28}` on `room-showcase.tsx` and `product-pages.tsx`; inspect mid-wipe frames at full 1920x1080 resolution.
- **Small, dark, or mismatched objects**: Make Scene 01's three inline objects bright and full line height; ensure every panel's words fit the object in their panel; let panel, mark-form, and product-page heroes break cleanly past edges and move gently; verify the Scene 10 landing frame at full size so the hero object touches the table surface at `<= 14% H` with a real contact shadow.
- **Mismatched rooms or washed-out room text**: Verify every Pexels room page is a real photograph (zero AI or 3D renders), choose bright sunlit interiors with identical `roomGrade`, and keep soft centered darkening behind white room capitals so they remain legible over windows.
- **Seam mismatch between scenes**: Keep exact `frame / 24` cut boundaries, keep S04's collapsed square geometry identical to S05's start, and keep S05's shrunken `CONFIG.mark` identical to S06's start.

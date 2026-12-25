# Paper hands stop-motion journey: house style

Read `plastic docs editing-principles` first and lock your five glue lines in `work/glue.md` before cutting.

A tactile overhead stop-motion journey (`15 to 45 s`; `36 s` default) built from real layered papers on a wooden table. One shared hero object — either vector paths or a cut-out photo/scan in its own aspect ratio — travels through **4 to 8 places** while paper itself becomes the world: a fold rises into a ridge, a torn edge opens into a new ground, a rolled tube bridges two worlds. As the hero moves, its surface shifts (`pencil` → `ink` → `wash` → `blueprint` → `color` for vector heroes, or subtle paper mount → blueprint frame → crisp full photo for image heroes), stepping **on twos** (`12` positions/s) while the camera drifts gently **on ones**. At the end, the hero arrives at a place that answers the opening, tiles lock together, and one held closing title stamps beside it.

## Format

| Thing | Value |
|---|---|
| Canvas & fps | Take `<W>`, `<H>`, `<FPS>` from the project (`plastic project canvas <project> --width <W> --height <H> --fps <FPS>`). Default shape: `1920x1080` or `1080x1920`. Portrait `1080x1920` switches gatefolds, sliding sheets, and the rolled tunnel to **vertical** motion natively. |
| Safe zone (9:16) | Keep titles, hero, tiles, and marks inside **8%–86% of width** and **12%–78% of height**. |
| Length | `15 to 45 s` (all scene timings are fractions of total length `D`). Choose 4 to 8 places to fit `D`. |
| Motion clock | Paper, hands, life events, and 3-frame boiling lines step at `12` positions/s (`Math.floor(frame / Math.max(1, Math.round(fps / 12)))`); outer content drifts gently on ones using integer pixels. |
| Export | H.264, `--size <W>x<H> --fps <FPS> --bitrate 12 --target-lufs -14 --limiter-ceiling-dbtp -1`. |

## Type and colour

Keep words sparse: **one title at the start (`CONFIG.openingTitle`) and one held title at the end (`CONFIG.closingTitle`, held at most `2 s`)**. No tiny corner labels, no figure tags, no subtitle lines under the closing words, no tile numbers.

| Role | Colour | Where it goes |
|---|---|---|
| Table | `#9E8464` (textured oak) | Overhead drafting table behind every sheet |
| Cream paper | `#EDE6D6` | Sketchbook sheets, rolled tunnel, title strips |
| Aged parchment | `#CBB692` | Desk mat, opening flaps, scraps |
| Kraft relief | `#B69168` | Folded ridge facets, torn edge sheet |
| Blueprint sheet | `#2F568D` | Cyanotype crossing (`#F4F8FC` chalk lines) |
| Crossing ground | `#3B6B82` | Textured sea or secondary ground & torn wave layers |
| Primary ink | `#231F1C` | Hero outlines and titles |
| Hero accent | `CONFIG.accent` (`#C84336`) | Accent fill, event accents, title underline |

| Role | Config field | Default |
|---|---|---|
| Opening & closing titles | `CONFIG.fonts.display` | `Fraunces, Georgia, serif` (weight 600–700, `5.6–5.8%` of `min(W, H)`) |
| Optional mono font | `CONFIG.fonts.mono` | `IBM Plex Mono, Inter, sans-serif` |

Install Google Fonts before rendering:
```sh
plastic fonts install "Fraunces" --styles 500,600,700
plastic fonts install "Inter" --styles 400,500,600,700
```
For custom local `.otf`/`.ttf` brand fonts, place them in `~/Library/Fonts` and verify the exact family name with `fc-list` before setting `CONFIG.fonts.display`.

For a brand mark beside the opening or closing title, pass `CONFIG.markPath` **and** `CONFIG.markViewBox` (never assume `0 0 100 100`), or pass `CONFIG.markImageKey` for a logo image asset.

## Hero: vector paths OR photo/scan

Every template accepts either form through `CONFIG.hero`:

- **Vector hero:** Set `viewBox`, `paths`, `fills`, and optional `construction`, `accentDot` (`{ cx, cy, r } | null`), and `blueprintFrame` (`true | false`). Dimensions derive from `viewBox`, and `opening-fold.tsx` uses `pathLength={1}` so any path length draws smoothly over its full timing.
- **Photo/scan hero:** Add a transparent cut-out PNG (`plastic media add <project> <file> --id hero --no-proxy`) and set `CONFIG.hero.imageKey = "hero"`. Every template reads the asset's natural aspect ratio (or `CONFIG.hero.imageAspect = height / width` as fallback) and renders it without distortion via `objectFit: "contain"`: muted entry in `opening-fold`, full crisp photo in `fold-and-tear`, dashed cyanotype frame in `blueprint`, and full vivid photo in `roll-tunnel`, `harbour`, and `align-close`.

## Pictures and hands: stock only

Gather real unbranded Pexels textures with `plastic stock` (`--aspect wide` for 16:9, `--aspect tall` for 9:16, `--aspect square` for 1:1). Add each file with a concrete ID:
```sh
plastic media add <project> <file> --id table --no-proxy
```
Check real clip sizes with `ffprobe` after `media add`, because listed stock dimensions can exceed downloaded files. Optimize textures to crisp JPEGs (`<= 1600 px` wide) and inspect every image at full size for logos or marks. Keep credits in `work/credits.txt`.

- **Table & papers:** `table`, `parchment`, `parchmentMottled`, `cream`, `creamCrisp`, `kraft`, `kraftAged`, `kraftCrumple`, `blueBp`, `blueSea`.
- **Hands (`hA_slide`, `hA_corner`, `hA_flat`, `hB_holdL`):** Use real photos of overhead bare hands on plain backgrounds (never medical gloves or half-transparent hands). Tested Pexels queries:
  - `"hand reaching white background top view"`
  - `"human hand open palm isolated white"`
  - `"woman hands top view white table empty"`
  Rotate bottom-cropped studio hands (`+90°` or `-90°`) so the wrist bleeds cleanly off the frame edge. Cut out with `plastic media cutout <crop.jpg> --subject object -o <hand.png>`, and bake the **same warm top-left light, scale, grade, and soft contact shadow** into every hand PNG within a film. Keep every hand about as long as the hero (`~0.44 * min(W, H)`). **An arm always runs out of the frame, else no hand.** Default cap: up to four hand moments (opening gatefold unfold, ridge press from the lower edge, blueprint corner square, closing tile nudge). The torn sheet pulls back by itself with a small stop-motion shake.

## Scene grammar (method for 4 to 8 places)

All times are fractions of total length `D` (`15 to 45 s`). Pick 4 to 8 places (for example a paper boat from desk to sea and home, a glider across maps, or a postcard through cities). The last place must answer the first so the hero visibly arrives home.

| Job | Example range (`8` places) | What happens and how it joins | Template | Editing rules used |
|---|---|---|---|---|
| Hook (Place 1) | `0.000–0.133` | Aged scraps on oak table; hands swing open a 3-panel gatefold (left/right on 16:9, top/bottom on 9:16) revealing hero + one opening title + subtle paper event (`corner-gull` or `punched-dots`). | `opening-fold.tsx` | Beat sync, Camera, Motion design, Callbacks |
| Turn (style shift) | `0.133–0.267` | Spiral sketchbook slides in (sideways on 16:9, upward on 9:16); 3 torn tracing-paper layers glide against each other as hero shifts style under a drifting paper cloud (`thread-cloud`). | `fold-and-tear.tsx` (`sketch-wash`) | Match cuts, Speed ramps, Colour, Rhythm |
| Touch (folded ridge) | `0.267–0.400` | Two hands press a crumpled kraft sheet up from the lower edge into a folded ridge, then exit below frame; hero crests while punched paper dots fall (`paper-rain`). | `fold-and-tear.tsx` (`fold-hill`) | Beat sync, Motion design, Sound bridges |
| Reveal (torn edge) | `0.400–0.533` | The torn upper sheet pulls back by itself with a small stop-motion shake, exposing its white core and textured ground; a cut-out event moves behind the front strip (`paper-fish`). | `fold-and-tear.tsx` (`torn-coast`) | Pacing, Speed ramps, Colour, Sound bridges |
| Turn (blueprint) | `0.533–0.667` | Cyanotype sheet slides flat (sideways on 16:9, upward on 9:16) squared by one top-right hand; hero switches to white blueprint lines or dashed frame as route dots light (`punched-dots`). | `blueprint-tunnel.tsx` (`blueprint`) | Match cuts, Colour, Pacing |
| Payoff (rolled tunnel) | `0.667–0.800` | Self-rolling curved paper cylinder crosses center (vertical on 16:9, horizontal on 9:16) with a recessed arch cavity; hero enters in blueprint and emerges full colour (`tunnel-gulls`). | `blueprint-tunnel.tsx` (`roll-tunnel`) | Speed ramps, Motion design, Silence |
| Bridge (arrival prep) | `0.800–0.900` | Pale sage graph sheet with textured strip and optional `CONFIG.landmark` card (vector shapes or photo) guiding the hero toward home (`fish-beacon`). | `blueprint-tunnel.tsx` (`harbour`) | Beat sync, Rhythm, Sound bridges |
| Ending (answer Hook) | `0.900–1.000` | Brief top-edge hand nudges 4–6 unlabeled journey tiles into alignment (each supports `imageKey`, `motifPaths`, or preset `motif`) and exits; hero lands and **stops inside the final tile** beside one held closing title (`<= 2 s`). | `align-close.tsx` | Match cuts, Motion design, Silence, Callbacks, Hold a shot |

For a shorter `4–5` place film (`15–22 s`), keep **Hook**, one terrain beat (`fold-hill` or `torn-coast`), one crossing (`blueprint` or `roll-tunnel`), and **Ending**.

## Motion and export safety rules

- **Twos for craft, ones for camera:** `stopIdx = Math.floor(frame / Math.max(1, Math.round(fps / 12)))` steps every sheet, wave, hand, boil, and paper event. Continuous `time` drives gentle integer camera drift on the inner layer only.
- **Zero nested CSS `filter:`, SVG `blur()`, or CSS `backgroundImage`:** Always render paper textures via `<img src>` or SVG `<image href>`. Bake hand warmth and contact shadows into hand PNGs. Keep background images unscaled at integer coordinates for deterministic renders.
- **Exact JSX for tracks & clips:** Create every track (`Scenes`, `Foley`, `Foley2`, `Music`) before placing items, and put overlapping SFX on `Foley2`. For literal TSX, run `plastic source apply <project> work/timeline.tsx` without `--eval` (use `--eval` only for JS scripts with loops or variables):
```tsx
export default (
  <timeline aspect="16:9">
    <track id="Scenes" kind="video" name="Paper Scenes">
      <code id="s01" start={0} end={4.8} codeComposition={{ width: 1920, height: 1080, assets: { table: "table" }, source: "..." }} />
    </track>
    <track id="Foley" kind="audio" name="Paper Foley">
      <audio id="tap1" src="sfx_tap" start={0.16} end={0.32} in={0} out={0.16} volume={34} />
    </track>
    <track id="Foley2" kind="audio" name="Paper Foley Layer">
      <audio id="flip1" src="sfx_flip" start={0.58} end={1.0} in={0} out={0.42} volume={68} pan={-0.25} />
    </track>
    <track id="Music" kind="audio" name="Plucked Bed">
      <audio id="bed" src="music_plucked" start={0} end={36} in={0} out={36} volume={64} audioFadeIn={{ duration: 0.2 }} audioFadeOut={{ duration: 0.9 }} />
    </track>
  </timeline>
);
```
Optional subtle warm grade over a scene track:
```tsx
<track id="Grade" kind="adjustment" name="Warm Paper">
  <adjustment id="g1" start={0} end={36} colorGrade={{ temperature: 0.04, contrast: 0.03 }} />
</track>
```

## Sound map

- **Music bed:** Warm light plucked acoustic bed (`plastic music <project> calm --bpm 100` layered, or local synthesis; try `plastic stock "<mood>" --audio` second because Openverse often returns HTTP 429). Leave brief quiet dips inside the rolled tunnel and right before the closing title stamp.
- **Paper foley:** Real tactile cues (`tap`, `flip`, `pencil`, `slide`, `fold`, `tear`, `stamp`) split cleanly across `Foley` and `Foley2` with subtle stereo `pan`.
- **Master:** Export with `--target-lufs -14 --limiter-ceiling-dbtp -1`.

## Templates

Copy all 4 files from `<project>/recipe/templates/` into `work/`, edit only each scene's `CONFIG` block, and verify with `plastic code check work/<scene>.tsx --width <W> --height <H> --fps <FPS> --duration <D> --sheet check.png`.

| Template | Purpose | Key `CONFIG` fields |
|---|---|---|
| `opening-fold.tsx` | Hook: table, scraps, 3-panel gatefold (left/right or top/bottom), vector or photo hero, opening title, mark, `event` | `openingTitle`, `accent`, `ink`, `paper*`, `fonts`, `markPath`, `markViewBox`, `markImageKey`, `event`, `showHands`, `duration`, `hero` (`imageKey`, `imageAspect`, `accentDot`, `viewBox`, `paths`, `fills`, `construction`), `deskScraps` |
| `fold-and-tear.tsx` | Paper terrain acts: `sketch-wash` (3 torn tracing-paper wave layers), `fold-hill`, `torn-coast` | `mechanic`, `event`, `accent`, `seaColor`, `washColor`, `ink`, `paper*`, `showHands`, `duration`, `hero` |
| `blueprint-tunnel.tsx` | Crossing & transform acts: `blueprint`, `roll-tunnel` (with recessed arch on both 16:9 and 9:16), `harbour` | `mechanic`, `event`, `accent`, `blueprintColor`, `seaColor`, `ink`, `paper*`, `showHands`, `duration`, `hero` (`blueprintFrame`, `accentDot`, `imageKey`), `landmark` (`imageKey`, `viewBox`, `elements`, `beaconX`, `beaconY`) |
| `align-close.tsx` | Ending: 4–6 unlabeled tiles align, hero stops inside the final tile, one held closing title (`<= 2 s`) | `closingTitle`, `accent`, `ink`, `paper*`, `fonts`, `markPath`, `markViewBox`, `markImageKey`, `showHands`, `duration`, `tiles` (`imageKey`, `motifPaths`, `motifViewBox`, `motif`, `tex`, `bg`, `fromX`, `fromY`, `rot`), `hero` |

## Common failures checklist

- **Hardcoded leftover example parts:** When replacing `CONFIG.hero`, set `accentDot: null`, `blueprintFrame: false`, replace `CONFIG.landmark` (or set `null`), and provide `tile.imageKey` or `tile.motifPaths` instead of the default boat motifs.
- **Sticker or half-transparent hands:** Keep hands opaque, same light/scale/grade, with wrists leaving the frame edge.
- **9:16 clipping or safe-zone overflow:** Inspect portrait frames at full size; verify titles stay between `12%` and `78%` height and `8%` and `86%` width.
- **Flat tunnel or missing arch on 9:16:** Confirm `roll-tunnel` shows the horizontal recessed arch cavity centered on the hero path.
- **Negative `inset` border stripes:** Keep backdrops at `left: 0, top: 0, width, height`.
- **Command mismatch on `source apply`:** Use `export default (<timeline>...</timeline>);` and omit `--eval` for literal TSX.

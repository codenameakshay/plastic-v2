# Story trailer: house style

A whole book or story told in ~15 seconds at 24 fps across eight tactile print-and-darkroom beats: folded aged paper, deep ink black, weathered neutrals, and one stamp crimson — nothing else. Huge tight lowercase Didone serif (~85% of frame width) overlaps physical objects drawn from the book itself, every scene drives directly into the next through continuous camera plunges or shape match cuts, and a dry, low storyteller carries one true beat per spoken phrase.

Read `plastic docs editing-principles` first and lock the five lines in `work/glue.md` before the first cut. Only use books in the public domain or where you hold the rights.

## Format

| Thing | Value |
|---|---|
| Frame | `1920x1080` (16:9), `24 fps`. Every template adapts cleanly to `1080x1920` (9:16) via `CONFIG` only. |
| Length | ~15 s (`15.125 s` / 363 frames in the reference cut). 35–45 spoken words across 8 clipped phrases (~1.4–2.1 s each). |
| Export | H.264, `plastic export <project> <out> --size <W>x<H> --fps 24 --bitrate 12 --target-lufs -14 --limiter-ceiling-dbtp -1`, stereo 48 kHz, -14 LUFS (±0.5), true peak `<= -1.0 dBTP`. |

## The eight story beats (with *Frankenstein* as the example)

Never copy another book's props. Keep the **same eight-beat story structure, typography, palette, and camera moves**, while configuring **eight objects drawn straight from your book** through each template's `CONFIG`:

1. **Beat 1 — The cover & premise (`title-stamp.tsx`):** Names the book and stamps its archival hook (year, place, verdict). *Example (*Frankenstein*):* `frankenstein` on a folded 1818 title page slammed by `INGOLSTADT 1818 / SEALED / PRIVATE EDITION`.
2. **Beat 2 — The inciting artifact (`assembled-plate.tsx`):** Introduces the physical object that launches the plot, assembling or marking it on the beat (`plateKind: "anatomy" | "chart" | "broadsheet"`). *Example:* an 1818 anatomical plate whose cranium, thorax, and limbs slide together and get stitched with black thread (`he builds a man.`).
3. **Beat 3 — The awakening / gaze (`lens-eye.tsx`):** Pulls back from an opening eye framed in a period optical mount (`frameKind: "lantern-slide" | "brass-lens" | "keyhole"`), then plunges into the pupil. *Example:* the creature's opening eye inside an Ingolstadt lantern-slide lens (`it opens its eyes.`).
4. **Beat 4 — The written plea or secret (`pinned-letter.tsx`):** Shows the turning message in the story writing itself in cursive (`WriteOn`) on a folded pinned letter, exiting through an expanding crimson portal. *Example:* *"make me a companion"* (`no name.`).
5. **Beat 5 — The threshold (`window-silhouette.tsx`):** Places the outsider silhouette outside a glowing window (`windowScene: "cottage" | "cabin" | "city"`; `windowPeople: "family" | "plotters" | "alone" | "none"`) with bright light behind the black headline. *Example:* the creature outside the De Lacey cottage watching the family inside (`alone in the dark.`).
6. **Beat 6 — The trail & escalation (`map-pinboard.tsx`):** Traces three real stops from the story across an antique map (`mapStyle: "europe-arctic" | "atlantic-island" | "grid"` or custom `coastPaths`) with taut red string and three stamped halftoned plates. *Example:* `GENEVA -> ORKNEY -> ARCTIC ICE`, stamped `TAKEN` (`he takes everyone.`).
7. **Beat 7 — The reckoning (`ice-lantern.tsx`):** Isolates the protagonist under one low hanging lantern (`setting: "ice" | "deck" | "street" | "floor"`, with or without a background photo) with luminous mist behind the colossal `X = Y` revelation. *Example:* lone figure on fractured Arctic ice (`maker = monster`).
8. **Beat 8 — The closing poster (`woodcut-poster.tsx`):** Locks the standing figure on the baseline between the closing words (`figureMode: "between"`) or replacing `I` (`figureMode: "replace-i"`) beneath a stark two-tone woodcut eye band. *Example:* woodcut eyes + `THE` [figure] `MONSTER`.

### More book-object examples

| Beat | *Treasure Island* (Stevenson, 1883) | *The Hound of the Baskervilles* (Doyle, 1902) | *Dracula* (Stoker, 1897) |
|---|---|---|---|
| 1 Title stamp | `treasure island` / `CASSELL 1883 / TREASURE` | `baskervilles` / `LONDON 1902 / CASE OPEN` | `dracula` / `WHITBY 1897 / QUARANTINE` |
| 2 Printed plate | `plateKind: "chart"` (Flint's island map + red `X`) | `plateKind: "broadsheet"` (Devon chronicle + redactions) | `plateKind: "broadsheet"` (*Demeter* manifest + redactions) |
| 3 Eye in lens | `frameKind: "brass-lens"` (spyglass compass bezel) | `frameKind: "keyhole"` (watching through keyhole) | `frameKind: "keyhole"` (castle door keyhole) |
| 4 Pinned letter | *"dead men bite no more"* | *"keep away from the moor"* | *"the castle is a prison"* |
| 5 Lit window | `windowScene: "cabin"`, `windowPeople: "plotters"` | `windowScene: "city"`, `windowPeople: "alone"` | `windowScene: "city"`, `windowPeople: "none"` |
| 6 Map & string | `mapStyle: "atlantic-island"`: Bristol -> Hispaniola -> Skeleton I. | `mapStyle: "grid"`: Baker St. -> Dartmoor -> Grimpen Mire | `mapStyle: "grid"`: Carpathians -> Whitby -> London |
| 7 Low-light `X = Y` | `setting: "deck"`: `silver = mutiny` | `setting: "street"`: `legend = murder` | `setting: "floor"`: `blood = life` |
| 8 Woodcut poster | `TREASURE` [fig] `ISLAND` | `THE` [fig] `HOUND` | `THE` [fig] `COUNT` |

## Pictures, paper & halftone rules

- **Real Pexels stock photos and video only — never AI-generated images or video.**
- **8 MiB per-asset code-graphic limit:** after `plastic media cutout <project> <id> -o work/standing-cut.png`, always shrink the cutout to at most 1600 px on the long edge (`sips -Z 1600 work/standing-cut.png`) before `plastic media add`. Full-resolution cutouts easily exceed 8 MiB and fail graphic rendering.
- **Paper must look physical:** layer BOTH a stained aged parchment texture (`paper`) AND a real creased/folded paper texture (`paperFold`) over SVG fold creases, foxing stains, paper fibres, and an uneven hand-torn deckled edge.
- **Real set typography on printed pages:** every plate or broadsheet uses real serif/monospace columns, double hairline rules, and captions in both 16:9 and 9:16 — never grey placeholder bars.
- **Zero recognisable stock faces with names, numbers, or crimes:** heavily halftone or discrete-threshold portraits until nobody can identify the model. On the map board (Scene 6), use moody location photos.
- **Opening eye (`eye`):** run `plastic media filmstrip` on the eye clip first to find the exact `in` second where the eyelids begin opening (`0.68 s` for clip `12041905`).
- Save every Pexels credit line in `work/credits.txt` and inspect every pick at full size for logos or watermarks.

## Type and colour

| Role | Font | Weight & Size (share of 1080p) | Colour & Readability |
|---|---|---|---|
| Opening title (Scene 1) | `Playfair Display` | 900, lowercase, fills **~88–90% width**, tracking `-0.056em` | `CONFIG.ink` (`#0a1316`) over aged paper (`#c6ba9c`) |
| Scene headlines (Scenes 2–6) | `Playfair Display` | 900, lowercase, fills **~85–88% width**, leading `0.84`, tracking `-0.055em` | `CONFIG.ink` over light paper OR bright light wash (Scenes 5 & 7) |
| Self-writing note (Scene 4) | `Cedarville Cursive` | 400, ~8.5% H, `WriteOn` slant `14°` | `#111411` sepia-black ink |
| Reckoning equation (Scene 7) | `Playfair Display` | 900, lowercase, fills **~88% width**, tracking `-0.056em` | `CONFIG.ink` over wide bright lantern-fog light behind silhouette |
| Closing poster lockup (Scene 8) | `Archivo Black` | 400, uppercase, fills **~92% width**, tracking `-0.045em` | `CONFIG.ink` (`#101413`) on cream paper (`#cbcab8`) |
| Archival stamps & plate notes | `Courier Prime` | 700, uppercase, wide tracking | `CONFIG.accent` (`#a21b19`) multiplied, or `CONFIG.ink` |

Install all four fonts before rendering:
- `plastic fonts install "Playfair Display" --styles 700,800,900`
- `plastic fonts install "Cedarville Cursive" --styles 400`
- `plastic fonts install "Archivo Black" --styles 400`
- `plastic fonts install "Courier Prime" --styles 400,700`

**Colour restraint (Rule 8):** aged paper (`#c6ba9c` / `#cbcab8`), deep ink black (`#0a1316`), weathered neutrals (`#74806e`, `#b7aa8b`, `#5b5c52`), and **one single accent (`CONFIG.accent`, default `#a21b19`)** for rubber stamps, wax seal, crimson portal (`color-mix(in srgb, accent 62%, #120000)`), and taut map string.

## Scene grammar (fractions of total length D)

Cut every scene on an exact `frame / 24` boundary. Keep one code graphic active per frame.

| # | Scene | From | To | Story job & motion | Template | Editing rules used |
|---|---|---|---|---|---|---|
| 1 | Cover & stamp slam | `0.0000` | `0.0992` | Title page slammed by red stamp (`MotionBlur` + 3f recoil), hold, `MotionBlur` plunge into black ink | `title-stamp.tsx` | 2 Beat sync, 6 Speed ramps, 7 Motion design, 8 Colour, 13 Hold |
| 2 | Inciting artifact plate | `0.0992` | `0.2342` | Folded folio (`anatomy`, `chart`, or `broadsheet`) with two real text columns in 16:9 and 9:16; pieces lock on beat; zoom into horizontal slit | `assembled-plate.tsx` | 1 Pacing, 2 Beat sync, 5 Match cuts, 6 Speed ramps |
| 3 | Optical lens & eye | `0.2342` | `0.3719` | `expo-out` pullback from opening eye inside `lantern-slide`, `brass-lens`, or `keyhole` on paper; `expo-in` `MotionBlur` zoom into pupil | `lens-eye.tsx` | 4 Camera (pull back), 5 Match cuts, 6 Speed ramps, 14 J-cut |
| 4 | Pinned letter | `0.3719` | `0.4904` | Tri-folded deckled letter emerges from pupil; headline + `WriteOn` cursive + inkwell/quill; expanding crimson portal matching Scene 5's window | `pinned-letter.tsx` | 5 Match cuts, 7 Motion design, 8 Colour, 14 J-cut |
| 5 | Threshold window | `0.4904` | `0.6116` | Portal recedes onto standing silhouette outside glowing `cottage`, `cabin`, or `city` window (`family`, `plotters`, `alone`, `none`); diagonal shadow wipe to 2f black | `window-silhouette.tsx` | 4 Camera (push in), 6 Speed ramps, 8 Colour, 14 J-cut |
| 6 | Route map & red string | `0.6116` | `0.7273` | Folded map (`europe-arctic`, `atlantic-island`, `grid`, or custom `coastPaths`) with stop-following dashed route, red string, and 3 stamped halftoned plates; string lifts into inverted V as board drops | `map-pinboard.tsx` | 2 Beat sync, 6 Speed ramps, 8 Colour, 10 Rhythm, 12 Callbacks |
| 7 | Low-lantern reckoning | `0.7273` | `0.8705` | Pitch dark -> hanging lantern flicks on over `ice`, `deck`, `street`, or `floor` (with or without photo), lighting pale fog behind `X = Y` and grounded silhouette; music drops to silence | `ice-lantern.tsx` | 2 Beat sync, 4 Camera (push in), 9 Silence, 12 Callbacks |
| 8 | Closing woodcut poster | `0.8705` | `1.0000` | Hard match-cut locking Scene 7's figure on the baseline between closing words (or replacing `I`) under stark two-tone woodcut eyes; deliberate hold | `woodcut-poster.tsx` | 2 Beat sync, 5 Match cuts, 9 Silence, 12 Callbacks, 13 Hold |

## Motion rules (with numbers)

- **Easing:** never linear on moves or entrances. Use `expoIn` / power curves (`u^2.25..2.75`) for plunges and portal expansion; `expoOut` (`1 - 2^(-10*u)`) for stamp impacts, word snaps, assembly (`0.54 s`), stitches/bearings (`0.14 s`), and pullback (`0.42 s`); subtle creep (`1.00 -> 1.05..1.07x`) during holds.
- **`MotionBlur`:** active ONLY during fast moves (`fps={24}`, `shutter={180}`, `samples={14..20}` — `samples={8}` on `map-pinboard.tsx`), crisp unblurred frames on holds.
- **Camera recoil:** `3–4` frames (`0.12–0.16 s`) damped sine vibration (`±0.7%` W, `±1.0%` H) on stamp impacts in Scenes 1 and 6.
- **Stepped film grain:** `12 fps` deterministic monochrome grain baked inside each graphic at `5.5%–6%` opacity.

## Timeline & sound map

Apply the video timeline **before** adding narration, music, and SFX — `plastic source apply` replaces all tracks, so adding audio afterwards prevents wiping the narration track (or copy `<track id="narration">` from `plastic source print <project> --tsx` into `work/timeline.tsx`). Minimal scene item in `work/timeline.tsx`:

```tsx
<code
  id="scene-3-lens-eye"
  start={85 / 24}
  end={135 / 24}
  codeComposition={{
    source: fs.readFileSync(path.resolve("work", "lens-eye.tsx"), "utf8"),
    width: W,
    height: H,
    assets: { paper: PAPER, paperFold: PAPER_FOLD, eye: { src: EYE, in: 0.68, loop: false } },
  }}
/>
```

- **Voice (after `plastic source apply`):** dry, low storyteller via ElevenLabs (`plastic voice <project> "<phrase>" --engine elevenlabs --voice <id> --speed 1.08 --stability 0.65 --style 0.12 --at <seconds>`), 8 phrases, 35–45 words total, <700 chars. Use 1–3 frame J-cuts on Scenes 3–6.
- **Music bed:** use `plastic music <project> tense --from 0 --to 12.875 --bpm 112 --volume 24` first (or `plastic stock --audio` as the alternative), duck under speech (`plastic audio duck <project> --music <id> --amount -9`), and **cut to pure silence at `0.851 D` (~0.30 s before Scene 8)** (Rule 9).
- **SFX (pass `--duration` when hits sit close together so clips do not overlap):**
  - `hit`: rubber stamp slams (Scene 1 `0.125 s`; Scene 6 `9.71 s`, `9.81 s`, `9.91 s` with `--duration 0.10`) and final poster slam (Scene 8 `13.167 s` with `--duration 0.20`, `13.375 s`).
  - `whoosh`: forward plunges & diagonal shadow wipe (Scenes 1–6 exits).
  - `click`: stitches/bearings (Scene 2), lantern flick-on (Scene 7 `11.125 s`), and equation words (Scene 7).
  - `riser`: short `0.83 s` swell ending at the pre-Scene-8 silence cut.

## Templates & CONFIG keys

Copy the 8 files from `<project>/recipe/templates/` into `work/`, edit ONLY each file's `CONFIG` block, and check every edited file WITH its real assets:
`plastic code check work/<file> --width <W> --height <H> --fps 24 --duration <D> --asset paper=work/paper.jpg --asset paperFold=work/fold.jpg ... --sheet check.png` (pass `eye=work/eye.mp4,in=0.68` for `lens-eye.tsx`).

| Template | Assets | Key `CONFIG` fields |
|---|---|---|
| `title-stamp.tsx` | `paper`, `paperFold` | `title`, `subtitleTop`, `stampTop`, `stampMid`, `stampBot`, `paper`, `ink`, `accent`, `stampStart`, `stampLand`, `zoomStart`, `zoomEnd` |
| `assembled-plate.tsx` | `paper`, `paperFold`, optional `portrait` (for `broadsheet`) | `plateKind` (`"anatomy" \| "chart" \| "broadsheet"`), `plateHeader`, `issueLine`, `leftColHeading`, `leftColText`, `leftColMeta`, `rightColHeading`, `rightColText`, `rightColMeta`, `figLabels`, `chartLabels`, `captionLine`, `lines`, `wordTimes`, `assembleStart`, `assembleEnd`, `stitchTimes`, `paper`, `ink`, `accent` |
| `lens-eye.tsx` | `paper`, `paperFold`, `eye` (`{src, in, loop:false}`) | `frameKind` (`"lantern-slide" \| "brass-lens" \| "keyhole"`), `slideLabelTop`, `slideLabelBot`, `plateCode`, `lines`, `wordTimes`, `paper`, `lensTint`, `ink`, `nextPaper`, `pullEnd`, `zoomStart`, `zoomEnd` |
| `pinned-letter.tsx` | `paper`, `paperFold`, `figure` | `headline`, `letterMeta`, `handwriting`, `writeStart`, `writeEnd`, `paper`, `wall`, `ink`, `accent`, `portalStart`, `portalEnd` |
| `window-silhouette.tsx` | `figure`, optional `forest` | `windowScene` (`"cottage" \| "cabin" \| "city"`), `windowPeople` (`"family" \| "plotters" \| "alone" \| "none"`), `lines`, `wordTimes`, `bg`, `lightColor`, `windowGlow`, `ink`, `accent`, `portalFinishEnd`, `wipeStart`, `wipeEnd` |
| `map-pinboard.tsx` | `paper`, `paperFold`, `photo1`, `photo2`, `photo3` | `headline`, `wordTimes`, `mapStyle` (`"europe-arctic" \| "atlantic-island" \| "grid"`), `coastPaths`, `seaLabels`, `placeLine`, `routePath`, `compassPos`, `stops` (`label`, `sub`, `x`, `y`, `portraitX?`, `portraitY?`, `tilt`, `assetKey`), `stampTop`, `stampMid`, `stampBot`, `stampTimes`, `pullStart`, `pullEnd`, `mapPaper`, `accent` |
| `ice-lantern.tsx` | `figure`, optional `ground` (or `ice`) | `setting` (`"ice" \| "deck" \| "street" \| "floor"`), `wallParts`, `revealOrder`, `revealTimes`, `lampOnAt`, `fogLight`, `skyMid`, `roomDark`, `ink` |
| `woodcut-poster.tsx` | `paper`, `paperFold`, `posterFace`, `figure` | `word1`, `word2`, `figureMode` (`"between" \| "replace-i"`), `word1At`, `word2At`, `paper`, `ink`, `faceCropY` |

## Checklist of common failures

- **Cutout PNG > 8 MiB:** always run `sips -Z 1600 work/standing-cut.png` right after `plastic media cutout`.
- **Voice track wiped by `plastic source apply`:** run `plastic voice` after `plastic source apply`, or copy `<track id="narration">` into `work/timeline.tsx`.
- **Overlapping `plastic sfx hit` warnings:** pass `--duration 0.10` / `--duration 0.20` when placing rapid hits.
- **Unbound assets in `code check`:** always pass `--asset key=path` so `code check` verifies real images, crops, and the 8 MiB limit.
- **Dark text lost on dark backgrounds (Scenes 5 & 7):** keep bright mist / lantern glow behind the full width of the black serif headline.
- **Wrong `in` offset on the eye video:** filmstrip the eye clip first so the eyelids open right at Scene 3 start.
- **SVG styling outside `style={{}}`:** keep `strokeWidth`, `strokeLinecap`, `strokeLinejoin`, `strokeDasharray`, and `textAnchor` inside `style={{}}`.
- **Frame-boundary rounding on `plastic look`:** pass mid-frame times `(frame + 0.5) / 24` to `plastic look --at` and `--fps 24` to `plastic verify`.

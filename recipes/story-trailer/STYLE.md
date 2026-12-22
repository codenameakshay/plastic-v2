# Story trailer: house style

A whole book or story told in ~15 seconds at 24 fps across eight tactile print-and-darkroom beats: folded aged paper, deep ink black, weathered neutrals, and one stamp crimson — nothing else. Huge tight lowercase Didone serif (~85% of frame width) overlaps the book's own physical objects, every scene drives directly into the next through continuous camera plunges or shape match cuts, and a dry, low storyteller carries one true beat per spoken phrase.

Read `plastic docs editing-principles` first and lock the five lines in `work/glue.md` before the first cut.

## Format

| Thing | Value |
|---|---|
| Frame | `1920x1080` (16:9), `24 fps`. Every template adapts cleanly to `1080x1920` (9:16). |
| Length | ~15 s (`15.125 s` / 363 frames in the reference cut). 35–45 spoken words across 8 clipped phrases (~1.5–2.1 s each). |
| Export | H.264, `plastic export <project> <out> --size 1920x1080 --fps 24 --bitrate 12 --target-lufs -14 --limiter-ceiling-dbtp -1`, stereo 48 kHz, -14 LUFS (±0.5), true peak `<= -1.0 dBTP`. |

## How to choose eight objects from any book

Never copy another book's props (no TVs, newspapers or case files unless they belong to *this* novel). Every trailer keeps the **same eight-beat graphic rhythm, typography, palette and camera moves**, while swapping in **eight physical objects drawn straight from the book's own text**:

1. **Beat 1 — Title page (`title-stamp.tsx`):** The book's own printed title page, hit by an archival rubber stamp named for its year, city, or archive.
2. **Beat 2 — The inciting artifact (`assembled-plate.tsx`):** A printed folio, engraving, chart, or ledger from the story whose parts slide into place or get marked/stitched/redacted on the beat (`plateKind: "anatomy" | "broadsheet" | "chart"`).
3. **Beat 3 — The gaze (`lens-eye.tsx`):** An opening eye seen through an optical frame that belongs to the book's era (`frameKind: "lantern-slide" | "brass-lens" | "keyhole"`), mounted on aged paper — pull back, then plunge into the pupil.
4. **Beat 4 — The written plea or secret (`pinned-letter.tsx`):** A folded, pinned letter, journal leaf, or diary page whose key line writes itself in cursive (`WriteOn`), exiting through an expanding crimson square portal.
5. **Beat 5 — The threshold (`window-silhouette.tsx`):** One clear standing silhouette outside a glowing window or doorway looking at shadows within — bright warm light behind the words so black type stays crisp.
6. **Beat 6 — The trail (`map-pinboard.tsx`):** An antique map or route board tracing three real places from the book with taut red string and three stamped, heavily halftoned landscape/object plates along the way.
7. **Beat 7 — The reckoning (`ice-lantern.tsx`):** The protagonist alone in the climax setting (`setting: "ice" | "workbench"`) under one low light with luminous mist behind the colossal `X = Y` revelation.
8. **Beat 8 — The poster (`woodcut-poster.tsx`):** A two-tone woodcut eye/brow band on aged cream paper with the cleanly cut standing figure grounded squarely between the closing words (`figureMode: "between"`) or replacing `I` (`figureMode: "replace-i"`).

### Three book-object examples

| Beat | *Dracula* (Stoker, 1897) | *Moby-Dick* (Melville, 1851) | *Alice's Adventures in Wonderland* (Carroll, 1865) |
|---|---|---|---|
| 1 Title stamp | `dracula` + stamp `WHITBY 1897 / QUARANTINE` | `moby-dick` + stamp `NANTUCKET 1851 / LOGBOOK` | `alice` + stamp `OXFORD 1865 / CURIOUS` |
| 2 Printed plate | Transylvania estate deed & ship manifest (`Demeter`), lines struck in ink | 19th-c. whaling anatomy plate & harpoon diagram sliding together | Engraved Victorian playing-card & pocket-watch plate assembling |
| 3 Eye in lens | Bloodshot eye inside a brass keyhole on parchment (`frameKind: "keyhole"`) | Eye inside a brass spyglass lens on a sea chart (`frameKind: "brass-lens"`) | Wide eye peering through a tiny garden keyhole (`frameKind: "keyhole"`) |
| 4 Pinned letter | Jonathan Harker's shorthand journal: *"the castle is a prison"* | Ship's log page: *"from hell's heart i stab at thee"* | Tagged paper note: *"drink me — eat me"* |
| 5 Lit window | Lone cloaked figure outside a lit Whitby bedroom window | Lone captain silhouette facing a glowing cabin porthole | Small standing girl silhouette facing a glowing tiny garden door |
| 6 Map & string | Route map: `CARPATHIANS` -> `WHITBY` -> `LONDON` with red string & stamped halftones | Ocean chart: `NANTUCKET` -> `CAPE HORN` -> `PACIFIC` with red string & stamped sea plates | Croquet-ground map: `RABBIT HOLE` -> `TEA TABLE` -> `COURTROOM` with red string |
| 7 Low-light `X = Y` | Figure under one crypt lamp: `blood = life` | Figure on wet deck under ship's lantern: `whale = god` | Figure on dark checkered floor under one lamp: `dream = mad` |
| 8 Woodcut poster | Woodcut eyes + `THE` [figure] `COUNT` | Woodcut eyes + `WHITE` [figure] `WHALE` | Woodcut eyes + `DOWN` [figure] `THE HOLE` (or `AL[fig]CE`) |

## Pictures, paper & halftone rules

- **Real Pexels stock photos and video only — never AI-generated images or video.**
- **Paper must look physical:** layer BOTH a stained aged parchment texture (`paper`) AND a real creased/folded paper texture (`paperFold`) over SVG fold creases, foxing/tea stains, subtle paper fibres, and an uneven hand-torn deckled edge (`clipPath`). Never use flat beige or grey rectangles.
- **Real set typography on printed pages:** every plate, broadsheet, or specimen sheet uses real set serif/monospace columns, double hairline rules, figure labels and captions — never grey placeholder bars.
- **Zero recognisable stock faces with names, numbers or crimes:** heavily halftone or discrete-threshold any portrait (`feComponentTransfer type="discrete"` + engraved line screen) until nobody can identify the model. On the map board (Scene 6), prefer heavily halftoned landscapes/places (mountains, cabins, ships, ice) rather than mugshots.
- **Clean standing cutout (`figure`):** cut out a full-body upright standing silhouette in a coat/cloak from a solid-backdrop Pexels photo (`plastic media cutout`) and crush to pure ink (`brightness(0)`) so the exact same grounded figure links Scene 5 (outside the window), Scene 7 (on the ice/floor with a real contact shadow), and Scene 8 (standing squarely on the baseline between the closing words — never floating or leaning awkwardly).
- **Opening eye (`eye`):** Pexels video (`plastic stock "human eye close up staring" --video --aspect wide --limit 8`). Always run `plastic media filmstrip` first to find the exact `in` second where the eyelids begin opening (`0.68 s` for clip `12041905`).
- Save every Pexels credit line in `work/credits.txt` and inspect every full-size pick for logos or watermarks.

## Type and colour

| Role | Font | Weight & Size (share of 1080p) | Colour & Readability |
|---|---|---|---|
| Opening title (Scene 1) | `Playfair Display` | 900, lowercase, fills **~88–90% width** (up to ~50% H), tracking `-0.056em` | `CONFIG.ink` (`#0a1316`) over aged paper (`#c6ba9c`) |
| Scene headlines (Scenes 2–6) | `Playfair Display` | 900, lowercase, fills **~85–88% width** (~20–24% H in 16:9), leading `0.84`, tracking `-0.055em` | `CONFIG.ink` over light paper OR bright luminous light wash (Scenes 5 & 7) |
| Self-writing note (Scene 4) | `Cedarville Cursive` | 400, ~8.5% H, `WriteOn` left-to-right slant `14°` | `#111411` sepia-black ink |
| Reckoning equation (Scene 7) | `Playfair Display` | 900, lowercase, fills **~88% width** (~25% H), tracking `-0.056em` | `CONFIG.ink` over wide bright lantern-fog light (`#eae4cf` -> `#d4ceb8`) behind silhouette |
| Closing poster lockup (Scene 8) | `Archivo Black` | 400, uppercase, fills **~92% width** (~21% H), tracking `-0.045em` | `CONFIG.ink` (`#101413`) on cream paper (`#cbcab8`) |
| Archival stamps & plate notes | `Courier Prime` | 700, uppercase, wide tracking | `CONFIG.accent` (`#a21b19`) multiplied, or `CONFIG.ink` |

Install all four fonts before rendering:
- `plastic fonts install "Playfair Display" --styles 700,800,900`
- `plastic fonts install "Cedarville Cursive" --styles 400`
- `plastic fonts install "Archivo Black" --styles 400`
- `plastic fonts install "Courier Prime" --styles 400,700`

**Colour restraint (Rule 8):** aged paper (`#c6ba9c` / `#cbcab8`), deep ink black (`#0a1316`), weathered neutrals (`#74806e` lens tint, `#b7aa8b` map parchment, `#5b5c52` polar mist), and **one single accent (`CONFIG.accent`, default `#a21b19`)** used ONLY for the red rubber stamps, the wax seal, the expanding crimson portal (`color-mix(in srgb, accent 62%, #120000)`), and the taut map string. Always put bright light behind black text in dark scenes (Scenes 5 and 7) so every word is readable at a glance.

## Scene grammar (fractions of total length D)

Cut every scene on an exact `frame / 24` boundary (full precision via `timeline.tsx`). Keep one code graphic active per frame.

| # | Scene | From | To | What | Template | Editing rules used |
|---|---|---|---|---|---|---|
| 1 | Title & stamp slam | `0.0000` | `0.0992` | Deckled folded title page + ~89% W lowercase title hit by tilted red stamp (`MotionBlur` + 3f recoil), slow push, exponential `MotionBlur` plunge into black ink | `title-stamp.tsx` | 2 Beat sync, 6 Speed ramps, 7 Motion design, 8 Colour, 13 Hold |
| 2 | Assembled archival plate | `0.0992` | `0.2342` | Folded deckled folio plate with real set serif columns & rules; book-specific parts slide together and black surgical stitches (or redaction bars) lock on beat; exponential zoom into horizontal slit | `assembled-plate.tsx` | 1 Pacing, 2 Beat sync, 5 Match cuts, 6 Speed ramps |
| 3 | Lantern-slide lens & eye | `0.2342` | `0.3719` | `expo-out` pullback from opening eye inside a round brass lantern-slide lens on folded archival specimen paper (no TV); ~85% W headline overlaps rim; `expo-in` `MotionBlur` zoom into dark pupil | `lens-eye.tsx` | 4 Camera (pull back), 5 Match cuts, 6 Speed ramps, 14 J-cut |
| 4 | Pinned letter | `0.3719` | `0.4904` | Tri-folded deckled letter emerges out of pupil; huge lowercase headline + `WriteOn` cursive line + grounded inkwell/quill; expanding crimson square portal reveals Scene 5 inside | `pinned-letter.tsx` | 5 Match cuts, 7 Motion design, 8 Colour, 14 J-cut |
| 5 | Lone silhouette & lit window | `0.4904` | `0.6116` | Crimson portal finishes receding onto one clear standing silhouette outside a warm paned window with family shadows inside; bright warm mist backs ~85% W headline; diagonal blackout wipe to 2f black | `window-silhouette.tsx` | 4 Camera (push in), 6 Speed ramps, 8 Colour, 14 J-cut |
| 6 | Antique map & red string | `0.6116` | `0.7273` | Folded engraved route map tracing 3 real story locations with taut red string + 3 heavily halftoned plates slammed by red stamps; string pulls up into inverted V as board drops to darkness | `map-pinboard.tsx` | 2 Beat sync, 6 Speed ramps, 8 Colour, 10 Rhythm, 12 Callbacks |
| 7 | Ice sheet & low lantern | `0.7273` | `0.8705` | Pitch-dark night -> single low hanging lantern flicks on (1f flicker), lighting wide pale fog behind ~88% W `X = Y` letters and a standing figure with real contact shadow on fractured ice; music cuts to silence | `ice-lantern.tsx` | 2 Beat sync, 4 Camera (push in), 9 Silence, 12 Callbacks |
| 8 | Woodcut poster | `0.8705` | `1.0000` | Hard match-cut locking Scene 7's standing figure cleanly on the baseline between giant uppercase closing words beneath stark two-tone woodcut eyes on aged folded cream paper; deliberate hold | `woodcut-poster.tsx` | 2 Beat sync, 5 Match cuts, 9 Silence, 12 Callbacks, 13 Hold |

## Motion rules (with numbers)

- **Easing:** never linear on moves or entrances. Use `expoIn` / power curves (`u^2.25..2.75`) for camera plunges into ink, horizontal suture slit, eye pupil, and crimson portal expansion; `expoOut` (`1 - 2^(-10*u)`) for stamp impacts, word snaps, plate assembly (`0.54 s`), surgical stitches (`0.14 s`), and the eye-lens pullback (`0.42 s`); subtle continuous creep (`1.00 -> 1.05..1.07x`) during every hold so no shot freezes dead.
- **`MotionBlur`:** wrap moving compositions at `fps={24}`, `shutter={180}`, `samples={16..20}` ONLY during fast moves (stamp slam, ink plunge, slit zoom, eye pullback & pupil plunge, portal expansion, diagonal shadow wipe, map drop). Return crisp sharp frames on holds (`samples={1}` / unblurred).
- **Camera recoil:** `3–4` frames (`0.12–0.16 s`) damped sine vibration (`±0.7%` W, `±1.0%` H) on stamp impacts in Scenes 1 and 6.
- **Stepped film grain:** `12 fps` (`Math.floor(time * 12)`) fine monochrome CSS `repeating-radial-gradient` grain baked inside each scene graphic at `5.5%–6%` opacity.

## Sound map

- **Voice:** dry, low storyteller via ElevenLabs (`plastic voice <project> "<phrase>" --engine elevenlabs --voice <id> --speed 1.08 --stability 0.65 --style 0.12`), one call per phrase (8 phrases, 35–45 words total, <700 chars). Use 1–3 frame J-cuts on Scenes 3, 4, 5, and 6 so speech pulls the eye across cuts.
- **Music bed:** sparse dark tense pulse (`plastic music <project> tense --from 0 --to 12.875 --bpm 112 --volume 24`, optionally layered with a subtle sub-drone), ducked cleanly under narration (`plastic audio duck`), and **cut completely to pure silence at `0.851 D` (`~0.30 s` before Scene 8)** so the final woodcut poster slam hits out of dead quiet (Rule 9).
- **SFX (4 disciplined jobs):**
  - `hit`: rubber stamp slams (Scene 1 `0.125 s`, Scene 6 `9.71 s` / `9.81 s` / `9.91 s`) and final poster slam (Scene 8 `13.167 s`, `13.375 s`).
  - `whoosh`: forward camera plunges & diagonal shadow wipe (Scenes 1–6 exits).
  - `click`: surgical stitch snaps (Scene 2), hanging lantern flick-on (Scene 7 `11.125 s`), and equation word stamps (Scene 7).
  - `riser`: short `0.83 s` tension swell ending right at the pre-Scene-8 silence cut.
- **Loudness:** export with `--target-lufs -14 --limiter-ceiling-dbtp -1` and verify with `plastic audio loudness`.

## Templates & CONFIG keys

Copy the 8 files from `<project>/recipe/templates/` into `work/`, edit only each file's `CONFIG` block, and check every edited file with `plastic code check work/<file> --width <W> --height <H> --fps 24 --duration <D> --sheet check.png` (at both `1920x1080` and `1080x1920`).

| Template | Assets | Key `CONFIG` fields |
|---|---|---|
| `title-stamp.tsx` | `paper`, `paperFold` | `title`, `subtitleTop`, `stampTop`, `stampMid`, `stampBot`, `paper`, `ink`, `accent`, `stampStart`, `stampLand`, `zoomStart`, `zoomEnd` |
| `assembled-plate.tsx` | `paper`, `paperFold`, optional `portrait` | `plateKind`, `plateHeader`, `issueLine`, `leftColHeading`, `leftColText`, `rightColHeading`, `rightColText`, `captionLine`, `lines`, `wordTimes`, `assembleStart`, `assembleEnd`, `stitchTimes`, `paper`, `ink`, `accent` |
| `lens-eye.tsx` | `paper`, `paperFold`, `eye` (`{src, in, loop:false}`) | `frameKind`, `slideLabelTop`, `slideLabelBot`, `lines`, `wordTimes`, `paper`, `lensTint`, `ink`, `nextPaper`, `pullEnd`, `zoomStart`, `zoomEnd` |
| `pinned-letter.tsx` | `paper`, `paperFold`, `figure` | `headline`, `letterMeta`, `handwriting`, `writeStart`, `writeEnd`, `paper`, `wall`, `ink`, `accent`, `portalStart`, `portalEnd` |
| `window-silhouette.tsx` | `figure`, `forest` | `lines`, `wordTimes`, `bg`, `lightColor`, `windowGlow`, `ink`, `accent`, `portalFinishEnd`, `wipeStart`, `wipeEnd` |
| `map-pinboard.tsx` | `paper`, `paperFold`, `photo1`, `photo2`, `photo3` | `headline`, `wordTimes`, `stops` (`label`, `sub`, `x`, `y`, `tilt`, `assetKey`), `stampTop`, `stampMid`, `stampBot`, `stampTimes`, `pullStart`, `pullEnd`, `mapPaper`, `accent` |
| `ice-lantern.tsx` | `ice`, `figure` | `setting`, `wallParts`, `revealOrder`, `revealTimes`, `lampOnAt`, `fogLight`, `skyMid`, `roomDark`, `ink` |
| `woodcut-poster.tsx` | `paper`, `paperFold`, `posterFace`, `figure` | `word1`, `word2`, `figureMode`, `word1At`, `word2At`, `paper`, `ink`, `faceCropY` |

## Checklist of common failures

- **Dark text lost on dark backgrounds (Scenes 5 & 7):** always place bright warm mist / lantern glow directly behind the entire width of the black serif headline.
- **Undersized text:** word-scene headlines must fill ~85% of the frame width (not 45–60%). Check at both `1920x1080` and `1080x1920`, and stress-test 3-letter and 14-letter titles plus `#E4572E` / `Quillhaven`.
- **Flat digital paper or grey placeholder lines:** every paper surface needs `paper` + `paperFold`, creases, stains, fibres, and uneven edges; printed pages need real set columns and rules.
- **Recognisable stock faces or wrong book's props:** never put a clear stock portrait with a file number or crime tag on screen; halftone/threshold strongly, and use only objects true to the target novel.
- **Floating or leaning figure in Scene 7 or 8:** plant the standing figure squarely on the ice/floor with a real contact shadow in Scene 7, and squarely on the baseline between two words (or replacing `I`) in Scene 8.
- **Wrong `in` offset on the eye video:** filmstrip the eye clip first so the eyelids actually open right at the start of Scene 3.
- **SVG styling outside `style={{}}`:** keep `strokeWidth`, `strokeLinecap`, `strokeLinejoin`, `strokeDasharray`, and `textAnchor` inside `style={{}}` on every SVG node.
- **Frame-boundary rounding on `plastic look`:** pass mid-frame times `(frame + 0.5) / 24` to `plastic look --at` and `--fps 24` to `plastic verify`.

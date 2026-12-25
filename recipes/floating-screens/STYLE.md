# Floating screens launch film: house style

Read `plastic docs editing-principles` first and lock the five lines in `work/glue.md` before cutting.

A sunlit live-action launch film (typically `15 to 35 s`; `31.04 s` in the Plastic example) where an app leaves the phone or laptop and hangs in the air of a real place. It works at any canvas size `<W>x<H>` (`1080x1920` for 9:16 reels or `1920x1080` for 16:9 films) and any project frame rate `<FPS>`. Every beat follows a reusable visual grammar: hook pullback, tactile cause/tap, black dot-grid reveal intermission, sunlit outdoor vignettes, curved ring of screens behind a subject, quiet breath, hand-tracked touch prompt, payoff click/preview, calm wide close, and a short black dot-grid ending (`<= 2.0 s` recommended for reels).

## Format

| Thing | Value |
|---|---|
| Frame | `<W>x<H>` — set the current project's canvas with `plastic project canvas <project> --width <W> --height <H> --fps <FPS>`. Never create a second project. |
| Frame rate & length | Any `<FPS>` (`24`, `25`, `30`, `60`) and any target duration `D` (`15–35 s`). Put every cut on an exact `frame / <FPS>` boundary (9 decimals in TSX). |
| Phone safe area (`9:16`) | Keep important cards, labels, marks, and buttons between `8%` and `86%` of frame width and `12%` and `78%` of frame height. On portrait, `air-screens.tsx` respects `card.aspect` before `card.h` and clamps cards within `78%` width and `62%` height while preserving true aspect ratio. Leave vertical breathing room between stacked tilted cards (or offset `z` by `>= 60`) so 3D planes never intersect. |
| Export | H.264, `--size <W>x<H> --fps <FPS> --bitrate 12 --target-lufs -14 --limiter-ceiling-dbtp -1`. |

## Type and colour

Outdoor plates share one warm morning grade (note Plastic's `saturation` scale uses `1.0` as neutral, not `0.0`):

```tsx
<track id="grade" kind="adjustment" name="Morning Grade">
  <adjustment
    id="morning-warm"
    start={0}
    end={D}
    colorGrade={{
      wheels: { gain: { r: 0.07, g: 0.025, b: -0.07 }, gamma: { r: 0.025, b: -0.025 } },
      saturation: 1.08,
    }}
  />
</track>
```

Intermission and end card sit on pure `#000000` with a subtle evenly spaced dot grid (`#1E1E1E`). One brand accent (`CONFIG.accent`, default `#4DA3FF` in the example) drives active clips, touch ripples, caption tags, clicked buttons, and optional cycling end words; lighter and darker tints derive automatically via `color-mix()`.

| Role | Colour | Where it goes |
|---|---|---|
| Intermission / end canvas | `#000000` + `#1E1E1E` dots | Black plates (`intermission`, `endcard`), dot pitch `44 px` scaled by `min(W, H) / 1080` |
| Ambient sun rim | `CONFIG.lightColor` (`#FFF1D6`) | Directional specular border and soft sheen across glass cards |
| Dark frosted glass | `rgba(18, 22, 28, 0.78)` | Floating UI chrome cards so white text stays crisp over bright skies |
| Primary ink | `#FFFFFF` | Labels, wordmarks, prompt text, playhead, final/held end line |
| Brand accent | `CONFIG.accent` | Active clip, prompt caret and ripple, clicked button glow, accent end line |

| Role | Config field | Weight | Size (% of `min(W, H)`) |
|---|---|---|---|
| Wordmarks & display | `CONFIG.fontSans` (example: `Plus Jakarta Sans`) | 500–700 | Intermission `9.5–10.5%`, end card `8.8–9.5%` (auto-scaled inside safe width for 3–14+ letter names) |
| Card UI & prompt text | `CONFIG.fontUi` (example: `Inter`) | 500–700 | Prompt text `34%` of pill height; card labels scale relative to card height |

**Fonts (`plastic docs fonts`)**:
- Install open-source Google Fonts with `plastic fonts install "<Family>" --styles 400,500,600,700,800` and set `CONFIG.fontSans` / `CONFIG.fontUi`.
- For project-local brand font files (e.g. `.woff2` / `.otf` that must stay inside the project folder instead of `~/Library/Fonts`), pass a `@font-face` rule using a base64 `data:font/woff2;base64,...` URL in `CONFIG.fontFaceCss` and set `CONFIG.fontSans` / `CONFIG.fontUi` to that family name.

**Brand marks**:
- Pass `CONFIG.markPath` + `CONFIG.markViewBox` (any viewBox, e.g. `"0 0 100 100"` or `"0 0 1024 1024"`) and optional `CONFIG.markFillRule`, **or** pass a PNG image asset key via `CONFIG.markAsset`. Avoid adding raw `.svg` files with `plastic media add`, because ffmpeg has no SVG decoder for poster generation — inline the `<path>` + `viewBox` or convert to PNG first.

## Pictures: stock video, real app captures, and compositing

Match `--aspect` to the canvas shape when searching Pexels video:
- `9:16` (`1080x1920`): `plastic stock "<query>" --video --aspect tall --sheet work/sheet.png`
- `16:9` (`1920x1080`): `plastic stock "<query>" --video --aspect wide --sheet work/sheet.png`
- `1:1` (`1080x1080`): `plastic stock "<query>" --video --aspect square --sheet work/sheet.png`

After `plastic media add`, run `ffprobe -v error -select_streams v:0 -show_entries stream=width,height,r_frame_rate,duration -of csv=p=0 <file>` on every downloaded clip to confirm its real resolution (stock listings can report a higher max resolution than the downloaded rendition). Never use AI-generated images or video, never repeat a clip in one video, and inspect full frames for third-party logos or watermarks. Keep credits in `work/credits.txt`.

- **Real app screens**: Bind portrait phone captures or cropped UI screenshots as assets and render them with `kind: "raw"` (zero added chrome, zero notch, zero button, true aspect ratio from the image or `card.aspectRatio`, optional `borderRadius` and `fit: "contain" | "cover"`).
- **Camera tracking (`plastic docs tracking`)**: On moving shots where a floating prompt or card tracks a hand or object, run `plastic track <project> <clip> --at <source-sec> --point <x,y,size>` on a high-contrast detail (wrist, strap, or corner) and put the returned `pin={{clip, point, offset}}` directly on the `<code>` element in `work/timeline.tsx` via `plastic source apply` (not `plastic set`, which rejects `pin`).
- **Behind-subject compositing (`plastic docs behind-subject-compositing`)**: Put `captionComposition={{mode:"behind-subject",fallback:"front"}}` directly on the `<code>` element in `work/timeline.tsx` via `plastic source apply` (not `plastic set`), then run `plastic mattes <project>` before preview/export.
- **Pre-declared tracks**: Declare empty `cards-front` and `cards-air` tracks in `work/timeline.tsx` before referencing them with `plastic graphic --track`.

## Scene grammar (fractions of total length `D`, adaptable to `15–35 s`)

Replace the example descriptions with any product's real footage, screens, and short labels.

| # | Beat (job) | From | To | What happens and how it joins | Editing principles (`plastic docs editing-principles`) |
|---|---|---|---|---|---|
| 1 | Hook pullback | `0.000` | `0.170` | Opens tight on one hero floating screen (`cameraStartScale: 2.35 → 1.0`, `cubic-in-out` with `MotionBlur`), pulling back to reveal real people in natural light with secondary cards drifting behind cutout subjects. | `pull-back`, `carry-motion`, `lead-with-one-color`, `frame-with-first-shot` |
| 2 | Tactile cause | `0.170` | `0.196` | Macro tap or click (trackpad, screen, button) with click SFX landing just before cutting to black. | `land-on-the-beat`, `show-click-before-result`, `sound-with-move` |
| 3 | Reveal intermission | `0.196` | `0.275` | Pure `#000000` dot-grid plate: up to 8 tilted 3D cards (including `raw` app captures, `phone` frames, `editor`, `timeline`, or `chart` cards) orbit around the centered brand mark, `introLabel`, `brandName`, and short `tagline`; optional cursor glides and clicks. | `land-on-the-beat`, `keep-material`, `lead-with-one-color`, `keep-one-beat`, `hold-the-big-word` |
| 4 | Context vignettes | `0.275` | `0.510` | 2–3 sunlit real-world shots joined by `whip-pan-left` (`0.20–0.22 s`, `expo-out`): floating cards hang in open air behind cutout people with soft lens DoF. | `cut-to-key-steps`, `pull-back`, `carry-motion`, `lead-with-one-color`, `keep-one-beat`, `sound-with-move` |
| 5 | Scale ring (optional) | `0.510` | `0.558` | Back-view person with arms raised; curved cylindrical ring of floating screens rotates gently behind the cutout silhouette. Skip on short `15–20 s` cuts if pacing prefers tighter beats. | `pull-back`, `keep-material`, `keep-one-beat` |
| 6 | Quiet breath | `0.558` | `0.585` | Close-up natural detail (e.g. eye looking up, still moment) paired with a `0.4–0.8 s` music dip before the interactive prompt reveal. | `silence-before-reveal`, `hold-the-big-word` |
| 7 | Hand-touch prompt | `0.585` | `0.666` | Subject reaches into open sky/space; frosted prompt pill pinned via `plastic track` to the hand reacts at `touchAt` (glow, scale pulse), expands, and types a short line. | `land-on-the-beat`, `show-click-before-result`, `lead-with-one-color`, `silence-before-reveal`, `sound-with-move` |
| 8 | Payoff click | `0.666` | `0.830` | Carried prompt pill transitions into the real result card (or `raw` app capture) over outdoor footage; cursor or touch highlights the key action. | `show-click-before-result`, `match-position-across-cut`, `keep-material`, `sound-with-move` |
| 9 | Calm wide close | `0.830` | `0.935` | Wide calm shot in matching daylight with one serene card floating behind the people, settling before the end card. | `frame-with-first-shot`, `hold-the-big-word` |
| 10 | Short end card | `0.935` | `1.000` | Pure `#000000` dot-grid lockup (`<= 2.0 s` for short reels): mark + `brandName` with either one held line (`endMode: "hold"`, recommended) or optional vertical word swap (`endMode: "swap"`). | `land-on-the-beat`, `pin-and-swap`, `frame-with-first-shot`, `hold-the-big-word` |

*Reference example (Plastic video editor, `16:9`, `24 fps`, `31.04 s`)*: opening group with tablet (`broll_sunset` inside `editor`), macro trackpad tap, 8-card black dot-grid intermission, three park/field vignettes (`golden-hour`, `wide-lawn`, `mountain-pasture`), sunrise raised-arms 7×2 ring, macro eye breath, hand-tracked sky reach typing `"Cut a morning launch reel"`, tree/bike creator preview clicking `Export`, wide park group close, and dot-grid ending (`Cuts → Captions → Stories → Together`).

## Motion rules (with numbers)

- **Damped spring reveals, zero linear easing.** Spatial cards enter with damped spring (`freq = 14.5`, `damp = 0.72`) over `0.45–0.58 s` and exit with `easeInOutCubic`.
- **Optical `MotionBlur` only on fast moves.** `samples = 10–14` (`shutter = 180`) on fast camera pullbacks, intermission entrances, and fast card slides; single sharp draw at rest.
- **Subtle lens depth of field.** Use `card.blur` (`0.6–1.8 px`) strictly for cards optically behind or ahead of the focal plane (never to fake motion blur).
- **Living air.** Keep `driftAmp = 0.005–0.008` so hovering cards breathe softly on holds.
- **Touch reactions (`touchAt`).** Triggers a `0.78 s` accent ripple (on chrome cards), `0.95 s` accent rim glow, and a subtle `9%` scale pulse.

## Sound map

- **Music bed (`0.00–D`)**: Use `plastic music <project> calm` for the sunlit opening (`0.00–0.196 * D`) and closing (`0.585 * D–D`), layered with `plastic music <project> upbeat --bpm 116` for the intermission through ring (`0.196 * D–0.558 * D`), leaving a quiet `0.4–0.8 s` dip during the breath beat (`0.558 * D–0.585 * D`). Search `plastic stock "<mood>" --audio` only as a secondary option.
- **Tactile SFX (`plastic sfx`)**: `click` on the tactile cause right before `intermission`, `whoosh` + `hit` into `intermission` (and optional cursor `click`), `whoosh` bridges on vignette whip-pans, `ding` / `pop` at `touchAt` on the hand-tracked prompt, `click` + `ding` on the payoff action, and soft `pop` tick on the end card (or each word swap when `endMode: "swap"`).
- **Master**: Export with `--target-lufs -14 --limiter-ceiling-dbtp -1`.

## Template

One universal template at `<project>/recipe/templates/air-screens.tsx`. Copy into `work/` per beat and edit only the `CONFIG` block at the top.

| Key `CONFIG` fields | What they control |
|---|---|
| `mode` | `"air"`, `"intermission"`, `"ring"`, or `"endcard"` |
| `brandName`, `introLabel`, `tagline`, `accent` | All brand copy and single brand accent (shades derived automatically via `color-mix()`) |
| `markPath`, `markViewBox`, `markFillRule`, `markAsset` | Flat SVG path with **any** `viewBox`, or a PNG image asset key |
| `fontSans`, `fontUi`, `fontFaceCss` | Display/UI font families plus optional embedded base64 `@font-face` CSS for project-local brand fonts |
| `lightAngle`, `lightColor`, `lightStrength` | Sun direction, rim warmth, and glass sheen intensity |
| `cards` (up to 8) | `kind`: `"editor"`, `"timeline"`, `"caption"`, `"prompt"`, `"image"`, `"preview"`, `"chart"`, or **`"raw"`** (plain unchromed crop of an app capture). Fields: `asset`, `aspect` (`"wide"`, `"square"`, `"phone"`, `"pill"`, `"strip"`), `aspectRatio`, `fit`, `borderRadius`, `rawFrame`, `x/y/z`, `rx/ry/rz`, `w/h`, `blur`, `revealAt`, `exitAt`, `touchAt`, `typeStart`, `typeDur`, `text`, `word`, `title`, `meta`, `clips`, `buttonLabel`, `chartPoints` |
| `ringCount`, `ringRadiusX`, `ringHeightRows`, `ringRotateDeg`, `ringAssets`, `ringCardTitles` | Curved cylindrical screen ring geometry, labels, and bound assets |
| `endMode`, `endLine`, `endWords`, `endWordStart`, `endWordStep`, `endFinalColor` | `"hold"` for one calm line (`<= 2.0 s` ending, default recommended for reels) or `"swap"` for vertical slot-swapping words |
| `cursor` | Optional animated pointer glide and click time |

## Common failures checklist

- **Landscape stock on a 9:16 canvas**: Always use `--aspect tall` for `9:16` and confirm real downloaded dimensions with `ffprobe`.
- **Clipped brand logo**: Always set `CONFIG.markViewBox` to match the SVG's real `viewBox`, or use a PNG via `CONFIG.markAsset` (never pass raw `.svg` to `plastic media add`).
- **Stretched or overflowing phone capture**: Use `kind: "raw"` (no notch/bar) with `aspect: "phone"` or `aspectRatio` matching the capture; keep portrait cards inside `8%–86%` X and `12%–78%` Y.
- **Monochrome footage from wrong `saturation`**: Neutral is `1.0`, not `0.0` — use `saturation: 1.08` with `wheels`.
- **Missing tracks or `plastic set` errors**: Declare empty `cards-front` / `cards-air` tracks before `plastic graphic --track`, and set `captionComposition` / `pin` in `work/timeline.tsx` via `plastic source apply`.
- **Long, slow ending**: Keep social-reel end cards `<= 2.0 s` with `endMode: "hold"`.
- **Third-party logos or repeated clips**: Check full-size frames of every stock clip before placing.

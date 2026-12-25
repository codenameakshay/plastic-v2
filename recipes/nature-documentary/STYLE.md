# Nature documentary: house style

Read `plastic docs editing-principles` first and lock the five lines in `work/glue.md` before cutting.

A dead-serious wildlife documentary filmed around ordinary people in an everyday habitat (any workplace, commute, kitchen, park, or daily ritual). Total seriousness carries the whole joke: a calm, warm, older narrator who treats every creature with affection and wonder (optionally broken once by a casual second voice for dialogue pivots); wide establishing shots of the habitat; long-lens peering shots past blurred door frames and foliage; slow motion at the wrong everyday moment; one extreme close-up; at most two movement-matched real animal cutaways; a cool teal-green documentary grade with deep green-tinted blacks and soft rolled-off highlights; rising strings into a sharp silence drop; and a dry final line returning to the opening habitat.

## Format

| Thing | Value |
|---|---|
| Frame | `<W>x<H>` — `1920x1080` (16:9), `1080x1920` (9:16), or `1080x1080` (1:1). All four templates adapt cleanly to both landscape and portrait. |
| Frame rate & length | `<FPS>` (24 fps classic documentary default). Any length `<D>` from **18 to 60 s** (default 38–45 s); scale voice word count as **`words ≈ 2.0–2.3 × D`**. All cuts sit on exact `frame / <FPS>` boundaries (nine decimals or exact fractions). |
| Export | H.264, `--size <W>x<H> --fps <FPS> --bitrate 12 --target-lufs -14 --limiter-ceiling-dbtp -1` (stereo 48 kHz, `-14 LUFS`, true peak `<= -1.0 dBTP`). |

## Track stacking order (create tracks before naming them)

In Plastic `timeline.tsx`, the **first `<track>` draws on top** (opposite of CSS DOM order). Always stack video tracks in this exact order:

1. `captions` — optional `captions-overlay.tsx` (9:16 social cuts only)
2. `ui-card` — optional real app screen card (kept **above** the grade track so brand colours and white UI stay accurate)
3. `titles` — `title-card.tsx` (opening/closing + optional logo mark) and `specimen-label.tsx`
4. `foreground` — `foreground-overlay.tsx` (doorframe, foliage parallax, and edge vignette)
5. `grade` — `<adjustment id="doc-grade" colorGrade={{...}} />`
6. `picture` — main footage `<clip>` items (never use unsupported `fit="cover"`)
7. Audio tracks below video: `narration`, `score`, `score-tension`, `ambience`, `birds`, `foley` (each overlapping bed on its own track).

## Type and colour

Only one accent (`CONFIG.accent`, default `#8EBAB2`) appears inside the title hairline, eyebrow, and specimen rule. All shades and soft glows derive automatically from `CONFIG.accent`. Override any font family (`titleFont`, `subFont`, `eyebrowFont`, `latinFont`, `monoFont`, `fontFamily`) in `CONFIG` to match a brand font (see `plastic docs fonts` to install Google Fonts or custom font files).

| Role | Default font (`CONFIG`) | Weight | Size (min floors enforced) | Colour |
|---|---|---|---|---|
| Opening & closing title | `Cinzel` (`titleFont`) | 500, uppercase, tracking `0.21em` (`0.14em` portrait) | `7.2%` height (`7.4%` width portrait), auto-scaled to fit safe width | `CONFIG.ink` (`#F2F5F4`) over `0.64–0.68` soft radial scrim |
| Title subtitle | `Cormorant Garamond` (`subFont`) | 400 italic, tracking `0.08em` | `3.5%` height (`>= 2.6%`) / `4.4%` width portrait | `96%` `CONFIG.ink` + dark drop shadow |
| Specimen Latin name | `Cormorant Garamond` (`latinFont`) | 600 italic | `5.2%` height / `6.4%` width portrait | `CONFIG.ink` (`#EDF2F0`) |
| Specimen metadata / plate | `IBM Plex Mono` (`monoFont`) | 500 uppercase, tracking `0.09–0.20em` | `2.62–2.75%` height / `3.2–3.4%` width portrait | `CONFIG.accent` & `94%` `CONFIG.ink` |
| 9:16 burned-in captions | `Cormorant Garamond` (`fontFamily`) | 600 | **`5.2%` of width** (`56 px` at 1080 wide), 2 lines max | `CONFIG.ink` (`#F4F6F5`) over soft bottom gradient |

Smallest text never drops below **`2.6%` of frame height at 16:9** or **`3.2%` of frame width at 9:16**. Keep phone-critical items inside the safe area: **`8%–86%` of width** and **`12%–78%` of height**.

Install default fonts before rendering:
```sh
plastic fonts install "Cinzel" --styles 400,500,600
plastic fonts install "Cormorant Garamond" --styles 400,400italic,500,600,600italic
plastic fonts install "IBM Plex Mono" --styles 400,500
```

## Documentary grade recipe (native Plastic effect)

Start the `<adjustment>` layer at **`0.0 s`** so Shot 1 and Shot 2 share one continuous film look. Start after Shot 1 **only** if Shot 1 is pure black or outer space.

```tsx
<track id="grade" kind="adjustment" name="Teal Documentary Grade">
  <adjustment
    id="global-doc-grade"
    start={0}
    end={D}
    colorGrade={{
      wheels: {
        lift:  { r: -0.042, g: 0.024, b: 0.028, y: -0.028 },
        gamma: { r: -0.034, g: 0.022, b: 0.026, y: -0.030 },
        gain:  { r: -0.012, g: 0.008, b: 0.018, y: -0.015 }
      },
      curves: {
        master: [[0.0, 0.008], [0.18, 0.145], [0.55, 0.500], [0.85, 0.800], [1.0, 0.920]]
      },
      saturation: 1.06
    }}
  />
</track>
```

Pair with `foreground-overlay.tsx` (`vignetteStrength: 0.56` when used alone; set **`0`** on any stacked second overlay so vignettes never double up).

For bright white surfaces (marble plates, pale tabletops), trim clip-level midtones/highlights down:
`<clip ... colorGrade={{ wheels: { gamma: { r: -0.04, g: 0.015, b: 0.025, y: -0.14 }, gain: { y: -0.12 } }, saturation: 0.92 }} />`

For warm stock clips (especially real animal cutaways with yellow/orange fur), cool them into the same teal-green glass:
`<clip ... colorGrade={{ wheels: { gamma: { r: -0.055, g: 0.020, b: 0.030, y: -0.03 } }, saturation: 0.84 }} />`

CLI shortcut for one clip:
```sh
plastic fx set <project> <clip-id> '{"colorGrade":{"wheels":{"gamma":{"r":-0.048,"g":0.018,"b":0.028,"y":-0.02}},"saturation":0.88}}'
```

## 9:16 framing, shorter cuts, and silent product moments

- **9:16 clip selection & reframing:** Search Pexels with **`--aspect tall`** (`--aspect wide` for 16:9, `--aspect square` for 1:1). After `plastic media add`, run **`ffprobe`** on every downloaded MP4 because Pexels JSON dimensions can exceed the actual file. Many portrait clips are `1080x2048` (`9:17.1`): scale them to **at least `1.07`** so they fill `1080x1920` edge-to-edge without black pillarbars. Keep heads inside the upper half (`10%–18%` top headroom).
- **20–34 s cuts:** Scale shot count calmly with `words ≈ 2.0–2.3 × D` — e.g. 6 shots / 45–55 words for 20–25 s, or 8–10 shots / 60–75 words for 28–34 s. Keep every role in order (hook → habitat → specimen → rival/match → stand-off → climax/silence → dry ending `<= 2.0 s`).
- **Product screen moment (`<= 2.0 s`, optional):** **A product screen is held in silence and never explained by the narrator.** Place a real portrait app capture (or a tight crop as a plain card with zero added phone chrome, notch, or fake buttons, in its true aspect ratio) on a `ui-card` track **above** the teal-green `grade` track so white UI and brand colours stay accurate. Give it a soft dark backdrop and slow `2%–4%` push over a quiet breath of strings, then hard-cut straight back to the habitat. No sales copy, no UI bounce.

## Captions for 9:16 social posts

Keep 16:9 clean with zero burned-in captions. For 9:16 social posts, place **`captions-overlay.tsx`** on the top `captions` track (same fixed phone safe position across every shot, `5.2%` of width, max two lines, soft bottom gradient, driven by `CONFIG.lines = [{ start, end, text }]`). Whenever 9:16 captions are active, move `specimen-label.tsx` to **`position: "top-left"`** so it never collides with the lower caption band. (If you prefer native editable captions instead, `plastic audio captions <project> --words 4 --preset classic --apply` works; native `y` offsets are design pixels from the frame center, positive downward.)

## Pictures: Pexels video only

- Search widely (`60+` candidates across 8–14 queries with `--video --aspect <ASPECT> --sheet`) so picks share matching light and feel like one film.
- Inspect full-size frames of every pick for logos, slogan mugs, holiday props, and accidental dates or numbers on slips/screens. Never reuse a clip. Keep every credit line in `work/credits.txt`.
- Use at most **two real animal cutaways**, matched in **head position, posture, and eyeline** to the human shot before them.
- **Note on video assets in `foreground-overlay.tsx`:** `<img src={fgAsset.url} />` is the documented Plastic contract for bound video clips (`plastic docs code`); Plastic supplies the decoded frame at `time + in` on every frame so real blurred foliage animates smoothly. Never use AI-generated images or video.

## Scene grammar (fractions of total film length D)

| # | Role | From | To | What happens and how it joins | Template | Editing rules used |
|---|---|---|---|---|---|---|
| 1 | Hook & Title Open | `0.000` | `0.078` | Opening habitat/planet slow push (`1.02→1.09`) with wide-tracked serif title; narrator J-cuts in near `0.02 D`. | `title-card.tsx` | Slow push (Camera), J-cut voice |
| 2 | Habitat & Prize | `0.078` | `0.311` | Wide establishing shot past blurred doorway parallax, then long-lens shot of the contested object under foliage parallax. | `foreground-overlay.tsx` | Pull back / scale (Camera), Lead with one colour / grade, Callback anchor, Hold premise |
| 3 | Specimen Intro | `0.311` | `0.444` | Solitary subject (exactly ONE person if narration says "solitary") with tiny field-guide label (`FIG. 01`, invented mock-Latin binomial). | `specimen-label.tsx` | Slow push (Camera), Single accent rule, Rhythm |
| 4 | Rival & Animal Match | `0.444` | `0.611` | Second subject peeks over cover; position/eyeline match-cut to real animal cutaway #1; closer shot in the same habitat. | `foreground-overlay.tsx` | Position match cut, Uneven-cut rhythm, J-cut voice |
| 5 | Stand-off & ECU | `0.611` | `0.757` | Cuts tighten as rising strings swell: close peering shot, extreme close-up of eyes, animal cutaway #2, blurred foliage breath wipe with leaf-rustle Foley. | — | Pacing (tight cuts), Beat tension, Match eyes, Carry motion, Foley bridge |
| 6 | Slow-Mo Climax & Silence | `0.757` | `0.833` | Decisive ordinary gesture in `0.55x` optical-flow slow motion (`speedInterpolation="flow"`) while strings crest; hard stop on strings leaving `0.9–1.2 s` pure room air + tiny Foley click. Optional silent product screen (`<= 2.0 s`, ungraded) sits here or right after the payoff. | — | Speed ramp / slow motion, Silence before reveal |
| 7 | Dry Ending & Callback | `0.833` | `1.000` | Quiet air leads into dry final line over aftermath (`0.78x`); hard cut to calm habitat callback shot with held closing title (`<= 2.0 s` final hold) + optional `markPath`/`markViewBox` or `assets.mark` and one resolving chord. | `title-card.tsx` | Silence breath, Habitat callback, Hold the ending |

## Motion rules (with numbers)

- **Clean hard cuts only.** No glossy wipes, flashes, or whip zooms between people.
- **Continuous slow observational drift.** Every clip carries `3%–7%` scale push (`ease-in-out`) — slight pull back (`1.13 → 1.08`) on the closing habitat callback.
- **Slow parallax foreground.** Drift `4%–5.5%` of frame width (`easeInOutSine`), `blurPx: 14–24` scaled by `min(W, H) / 1080`, feathered silhouettes — never hard straight-edge masks.
- **Wrong-moment slow motion.** `playbackSpeed={0.55}` with `speedInterpolation="flow"` on the single decisive ordinary gesture; `0.78` on quiet aftermath.
- **Calm typography.** Title fades in over `0.72 s` (`easeOutCubic`), subtle `1.8%` optical breathe, exits `0.55 s` (closing mode holds `<= 2.0 s`). Specimen rule draws down in `0.40 s`; captions fade calmly (`0.16 s` in / `0.14 s` out).

## Sound map

- **Voice (first):** Warm, older, calm British/neutral ElevenLabs library voice (`--speed 0.95..1.00 --stability 0.54..0.62 --style 0.10..0.18`; never imitate or name a real narrator). Optional **second casual voice** may break the spell once for dialogue pivots. Time drafts with macOS `say` first.
- **Habitat air (`0.00–D`):** Continuous quiet room tone + subtle hum (`volume: 34`) running unbroken even through the silence drop.
- **Birds (`~0.42–0.63 D`):** Distant morning birds panned left (`-0.35`, `volume: 38`) across peering/animal cutaways.
- **Score (layered strings):** Calm bed (`0.00–0.56 D`, ducked `-7 dB`), rising tension build (`0.51–0.83 D`, hard stop with `40 ms` fade-out before the silence drop), warm resolving chord (`0.90–1.00 D`). Try `plastic music` first, then `plastic stock --audio` (fall back to synthesized bowed strings if Openverse returns `429`).
- **Close Foley:** Quiet ceramic/prop tap, soft leaf rustle on the foliage wipe, delicate click/clink inside the silence hush.
- **Master:** Export with `--target-lufs -14 --limiter-ceiling-dbtp -1`.

## Templates

Copy templates from `<project>/recipe/templates/` into `work/`, edit only each file's `CONFIG` block, and verify at `<W>x<H>` with `plastic code check <file> --width <W> --height <H> --fps <FPS> --duration <D> --sheet check.jpg`.

| Template | Purpose | Key `CONFIG` fields | Assets |
|---|---|---|---|
| `title-card.tsx` | Wide-tracked serif opening/closing title + optional brand mark (`any viewBox`) + soft scrim | `title`, `subtitle`, `eyebrow`, `accent`, `ink`, `titleFont`, `subFont`, `eyebrowFont`, `markPath`, `markViewBox`, `markColor`, `markSizePct`, `mode`, `duration`, `fadeIn`, `fadeOut`, `scrimOpacity`, `showRule`, `verticalOffset` | `mark` (optional image) |
| `specimen-label.tsx` | Field-guide mock-Latin ID tag with drawn hairline rule & feathered glow | `latinName`, `commonName`, `habitat`, `plateCode`, `accent`, `ink`, `latinFont`, `monoFont`, `scrimBg`, `scrimOpacity`, `position`, `duration`, `enterDuration`, `exitDuration` | none |
| `foreground-overlay.tsx` | Hidden-camera doorway/foliage parallax layer & lens vignette | `mode`, `tint`, `accent`, `duration`, `parallaxShift`, `direction`, `side`, `edgeWidth`, `opacity`, `vignetteStrength`, `blurPx`, `useAsset` | `foreground` (optional real video/still) |
| `captions-overlay.tsx` | Quiet 9:16 documentary captions (`5.2%` width, 2 lines, soft bottom gradient, fixed safe place) | `fontFamily`, `fontWeight`, `fontStyle`, `ink`, `accent`, `scrimBg`, `gradientOpacity`, `fadeIn`, `fadeOut`, `fontWidthPct`, `bottomPct`, `leftPct`, `rightPct`, `textAlign`, `duration`, `lines` | none |

## Common failures checklist

- **Winking at the joke or explaining the app.** Keep the narrator utterly sincere; hold any product screen **in silence** without narrator explanation.
- **Wrong track order.** Remember the first `<track>` draws on top; putting `picture` first hides overlays, captions, and the grade.
- **Black pillarbars on `1080x2048` portrait clips.** Scale portrait clips taller than `9:16` to `>= 1.07`. Never pass unsupported `fit="cover"` to `<clip>`.
- **Mismatched props, extra people, or accidental text.** One person alone for "solitary"; same shoot for recurring props; check full-res frames for logos, stray numbers, or dates.
- **Double vignette or tinted white UI.** Set `vignetteStrength: 0` on stacked secondary overlays; keep real app UI cards **above** the teal-green grade track.
- **Specimen/caption collision on 9:16.** Move `specimen-label.tsx` to `position: "top-left"` whenever `captions-overlay.tsx` is active.
- **Milky grey blacks.** Never combine high `master[0]` lift with positive `lift.y`; anchor `master [0, 0.008]` with `lift: r:-0.042, g:0.024, b:0.028, y:-0.028`, saturation `1.06`.
- **Missing silence drop or hardcoded brand values.** Hard-stop strings `0.9–1.2 s` before the dry last line; test all templates with a 3-letter, 14+ letter, and `#E4572E` (`Quillhaven`) config at `1080x1920`.

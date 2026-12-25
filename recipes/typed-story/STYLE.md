# Typed story: house style

Read `plastic docs editing-principles` first and lock the five lines in `work/glue.md` before building.

A quiet, intimate film of any length (`6 to 60 s`; `48.0 s` default example) that tells a life or product story purely through what someone types or speaks into one input field. We never see a person. Shoot words close like faces (`>=4.5% H` at 16:9, up to `~8% H` on macro emotional beats, widening only 3 to 4 times). Changing `entry.light` washes the page over time with pure code shadow shapes — in **both** light and dark modes. Search results sit straight on the lit page in large serif type with a self-drawing highlighter and blurred ghost lines below. At `9:16`, the layout stays inside phone safe margins (`8%–86% W`, `12%–78% H`), wraps to 2–3 lines in a growing field, uses a soft concentric touch ring instead of a mouse arrow, and supports both dark and crisp white composer cards (`cardStyle: "dark" | "white"`) plus plain true-aspect app screenshot captures (`result.screenAsset`).

## Format

| Thing | Value |
|---|---|
| Frame | Any `<W>x<H>` matching the project canvas (`1920x1080` 16:9 or `1080x1920` 9:16 phone reel). Both templates adapt via `isPortrait = height > width`. |
| Frame rate & length | Any `<FPS>` (`30` default) and any length `<D>` (`6 s` short cut up to `60 s` story; `48.0 s` example). Times in `structure.json` are fractions of `<D>`. End card at most `2.0 s` (`1.8 s` default). |
| Safe area (9:16) | Important elements sit inside **`8%–86% W`** (`left: 8%, width: 78%`) and **`12%–78% H`**, leaving room for mobile app chrome. Set `CONFIG.safeArea: false` only if you intentionally want centered `90% W`. |
| Export | H.264, `--size <W>x<H> --fps <FPS> --bitrate 12 --target-lufs -14 --limiter-ceiling-dbtp -1`. |

## Type, brand fonts, marks, and colour

One brand accent (`CONFIG.accent`) leads the eye; mark, caret, focus ring, hover, glow, highlighter wash, voice mic orb, map pin, and amount underlines all derive from it.

| Role | Default `CONFIG` font | Weight | 16:9 size | 9:16 size |
|---|---|---|---|---|
| Field input | `fontSans` (`Plus Jakarta Sans`) | `400` | `4.5% H` (`~7–8% H` macro) | `5.6% W` (wraps 2–3 lines) |
| Suggestions | `fontSans` | `400–600` | `3.15% H` | `4.2% W` |
| Editorial result line | `fontDisplay` (`Fraunces`) | `600` | `5.4% H` | `7.2% W` |
| Composer amount | `fontDisplay` | `600` | `7.6% H` | `12.8% W` |
| Wordmark | `fontDisplay` | `600` | `6.4% H` (auto-scales 9+ chars) | `9.5% W` |
| Date & source meta | `fontMono` (`JetBrains Mono`) | `400–500` | `1.65–1.75% H` | `2.7–2.9% W` |

- **Brand fonts:** Every family is a `CONFIG` field (`fontDisplay`, `fontSans`, `fontMono`). Install Google Fonts with `plastic fonts install "<Name>" --styles 400,500,600,700`, or install/use your own `.ttf`/`.otf` file — see `plastic docs fonts`. Keep `fontWeight` at installed static weights (`400`, `500`, `600`, `700`).
- **Marks (any shape, any viewBox):** Pass `CONFIG.markPaths` + `CONFIG.markViewBox` (e.g. `"0 0 120 64"`) **or** set `CONFIG.markAsset` to an image key in `assets` (`height: sizePx, width: "auto", maxWidth: sizePx * 2.4, objectFit: "contain"` so wide marks never squish). Corner rounding is opt-in via `CONFIG.markRadius` (default `0`).

### `entry.light` presets (works in light AND dark modes)
- `"rain-night"`: cool slate rain tint, angled window cross shadow, softly sliding rain streaks (pale translucent streaks in dark mode so rain stays visible on dark grounds).
- `"cold-2am"`: midnight glow radiating from the field into cool-dark edges.
- `"morning-sun"`: warm amber-cream shaft + softly swaying blurred leaf shadows (warm low-alpha amber wash in dark mode, never blinding white).
- `"warm-lamp"`: cozy breathing tungsten pool from upper-right.
- `"afternoon"`: crisp daylight with slanted window cross shadow.
- `"winter-grey"`: hushed overcast slate draining warmth for wobble and held breaths (calibrated low-alpha grey-blue in dark mode — no white hotspot).

## Two modes from one CONFIG

- **`mode: "search"`**: Close-framed field, live suggestions, box-less serif result straight on the lit page with a self-drawing highlighter and blurred ghost lines (`blur(5.5px)`), plus architectural SVG neighborhood map (`result.kind: "map"`).
- **`mode: "composer"`**:
  - `composerStyle`: `"light" | "dark"`.
  - `composerLeadingIcon`: `"none" | "plus"`.
  - `voiceMode`: `true` reveals spoken phrase groups with a glowing accent mic orb and live waveform.
  - `thinkingGlowColors`: optional array of hex glow colors during the brief submit-to-result pause (empty derives from `CONFIG.accent`).
  - `cardStyle`: `"dark" | "white"` (default follows `composerStyle`; `"white"` gives high-contrast white cards with bold dark ink, accent share values, optional `chip.highlight: true`, and optional `result.confirmLabel` pill).
  - `result.screenAsset`: renders a cropped real app screen capture as a **plain card in its true aspect ratio** with no fake border, notch, or button chrome (keeps optional echoed prompt pill above).
  - Trailing control dims automatically when an entry has no `result` (personal/quiet turns).

## Typing hesitations (mirrored in `build_audio.py`)

- `typos: [{ type, pause, back, pauseAfter }]`: runs before `text` (or after `text` when `appendAfterText: true`).
- `replace: { prefix, wrong, pause, right, pauseAfter }`: keeps `prefix` on screen, types `wrong`, pauses, backspaces **only** `wrong`, then types `right`.
- `hesitate: { at, pause }`: mid-phrase pause at fraction `at` of `text`.
- Note on timing: `entry.duration` acts as a relative weight unless all entries sum to `CONFIG.duration`.

## Story grammar (fractions of `<D>`, by job)

| # | Job | From | To | Framing | Rules used (by name) |
|---|---|---|---|---|---|
| 1 | Hook & opening atmosphere | `0.00` | `0.12` | `macro` → `close` | Beat sync, Camera pull-back, Show tap/result, Lead with one colour |
| 2 | Early hesitation & light joke | `0.12` | `0.26` | `close`, `wide` | Pacing, Match cut, Rhythm across uneven cuts, Hold the punchline |
| 3 | Warmth & growth | `0.26` | `0.52` | `close`, `wide` | Pacing, Sound bridges across cuts, Product demo click→result |
| 4 | Turn / wobble | `0.52` | `0.72` | `close`, `macro` | Speed ramp feel (slow down to read), Colour drains with light |
| 5 | Held breath (`musicDip: true`) | `0.72` | `0.85` | `macro` | Silence before the reveal, Hold a shot (`1.0 s+` caret & light) |
| 6 | Callback / payoff (`musicBloom: true`) | `0.85` | `0.96` | `wide` or `close` | Callback to first shot & light, Lead with one colour |
| 7 | Ending (at most `2.0 s`) | `0.96` | `1.00` | hold | Silence decay, Callback framing, Hold a shot |

## Scripts & audio

Run `python3 <project>/recipe/build_audio.py --config work/typed-story.tsx --assets <audio-dir> --out work/master.wav --total <D>`.
- Reads `CONFIG` directly from `.tsx` or `.json` (single source of truth).
- Loads `piano.(wav|mp3)`, `typing.(wav|mp3)`, and **any** `<cue>.(wav|mp3)` named in `entry.sound` (prints warnings to stderr for missing cues).
- Shapes piano dynamically from `entry.musicDip: true` and `entry.musicBloom: true` — zero hardcoded entry IDs.
- Supports `replace` tail-backspace steps and `voiceMode` spoken groups with exact frame sync.
- Start with `plastic music <project> calm` (rename/copy to `piano.wav`) before trying `plastic stock "<mood>" --audio` (which can hit HTTP 429). If stock returns 429, warn and synthesize or fall back cleanly.
- If adding stock footage/stills behind or beside cards, pass `--aspect tall` for `9:16`, `wide` for `16:9`, `square` for `1:1`, and confirm real dimensions with `ffprobe` after `media add`.

## Exact timeline JSX example

```tsx
export default (
  <timeline aspect="9:16">
    <track id="graphics" kind="video" name="Graphics">
      <code id="main" start={0} end={10.2} codeComposition={{width:1080,height:1920,assets:{},source:"..."}} />
      <code id="end" start={10.2} end={12.0} codeComposition={{width:1080,height:1920,assets:{},source:"..."}} />
    </track>
    <track id="audio" kind="audio" name="Sound">
      <audio id="mix" src="master_audio" start={0} end={12.0} volume={100} />
    </track>
  </timeline>
);
```

For optional overall colour balance, add an adjustment track above graphics:
`<adjustment id="grade" start={0} end={12.0} colorGrade={{exposure:0.0,contrast:0.04,saturation:-0.05}} />`.

## Common failures checklist

- **Music arc or cues missing**: Always use `musicDip: true` / `musicBloom: true` / `slow: true` and read stderr warnings from `build_audio.py`.
- **Dark-mode white hotspot / invisible rain**: Never paint bright white washes on dark grounds; use the built-in dark `renderLightLayer` branch in both templates.
- **Wide marks squished into a square**: Always pass `markViewBox` (for SVG) or `markAsset` (sized by height with `width: "auto"`).
- **Phone safe-zone clipping**: Keep 9:16 field/cards within `8%–86% W` and `12%–78% H` (`safeArea: true` default).
- **Ending longer than 2 s**: Keep `end-card.tsx` duration `<= 2.0 s` with one held line.
- **Stale `config.json`**: Pass `work/typed-story.tsx` straight to `build_audio.py --config`.

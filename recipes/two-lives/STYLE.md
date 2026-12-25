# Two lives splitscreen: house style

Read `plastic docs editing-principles` first and lock the five lines in `work/glue.md` before cutting.

A silent-voice splitscreen film of **any length `D` (12 to 45 s)** about two people in two places sharing one frame, with **no line, border, or gutter** between the halves. Both **16:9** (left/right split at `x = W/2`) and **9:16** (top/bottom split at `y = H/2`) are full first-class formats — a 9:16 film can run the full 15–45 s arc or a tight 6–12 s cut.

Every pair locks one straight-on or top-down shape across the center seam within **6 px** at the first, middle, and last frame. The two halves live in **gentle** warm vs cool tones with equal brightness and contrast at the seam, drifting softly together from two-thirds onward. Near the end, the halves talk across the seam (an optional typing/deleting hesitation overlay via `unsaid-text.tsx`, or a real `1206x2622` portrait app capture straddling both halves via `seam-effect.tsx` `mode: "phone-bridge"` with optional tap ripple), the film breaks its rule once (one half goes dark and silent while the other waits), the split disappears into one unsplit frame, and an optional branded closing (`<= 2.0 s`: mark + name + one short line) resolves inside the phone safe zone.

## Format and safe area

| Thing | Value |
|---|---|
| Shapes | `1920x1080` (16:9, left/right split at `x = 960`) or `1080x1920` (9:16, top/bottom split at `y = 960`). Always pull **tall** stock (`--aspect tall`) for 9:16 and **wide** stock (`--aspect wide`) for 16:9. |
| Frame rate & length | Any fps (`25` or `30` typical) and any length `D` (`12 to 45 s`; endings **`<= 2.0 s`**). All cuts sit on exact `frame / fps` boundaries. |
| 9:16 safe area | Keep all text, marks, and phones between **`8%` and `86%` of the width** and **`12%` and `78%` of the height**. |
| Export | H.264, `--size <WxH> --fps <FPS> --bitrate 12 --target-lufs -14 --limiter-ceiling-dbtp -1`. |

## Type, custom fonts, and colour

There is **no voiceover**. Default to **two first names** at the opening (use city/place names only when the footage shows those places, and times only when any visible clock matches).

| Role | Default Font | Weight | Size (% of `min(W, H)`) | Notes |
|---|---|---|---|---|
| Opening labels (`over-footage`, 9:16 default) | `Josefin Sans` | 500 | `8.4%` (9:16), `6.8%` (16:9) | Lays the two names **large right over the first live pair** (no black screen, no black bars) with soft radial scrim + drop shadow. Auto-scaled down past 7 characters. |
| Opening labels (`on-black`, 16:9 default) | `Josefin Sans` | 400 | `2.5%` (16:9), `3.2%` (9:16) | Tiny tracked uppercase labels on `#000000` fading into pair 1. |
| Closing name / line (`closing-merge.tsx`) | `Josefin Sans` | 500 / 400 | Name `6.8%` (9:16) / `5.6%` (16:9), line `3.2%` / `2.8%` | Optional mark (any `viewBox` / aspect via `markPath` + `markViewBox`, or `assets.mark`), `brandName`, and one short `closingText`. Centered inside `8%–86%` W / `12%–78%` H. |
| Unsaid typed text (`unsaid-text.tsx`) | `Inter` | 500 | Auto-fit inside quad | Neutral translucent card; no platform colors or bubble tails. |

Install Google Fonts before rendering:
```sh
plastic fonts install "Josefin Sans" --styles 300,400,500
plastic fonts install "Inter" --styles 400,500
```
For a **brand's own font** (`.ttf`/`.otf`/`.woff2`), install the font file into `~/Library/Fonts/` on macOS so headless rendering sees it, then set `CONFIG.fontFamily` in every template (all four templates honor `CONFIG.fontFamily` with `"Inter", sans-serif` as fallback).

Colour rules: keep warm (`CONFIG.accentA`, default `#D8A673`) vs cool (`CONFIG.accentB`, default `#6F97B8`) **gentle** with equal brightness and contrast at the seam. Never push warmth into neon orange. From roughly `0.60 D` onward, taper both halves toward neutral so they meet cleanly in one unified tone (`color-mix(in srgb, CONFIG.accentA 76%, CONFIG.accentB 24%)`).

## Pictures and 9:16 math

Always pair **two distinct real Pexels videos** (never mirror two halves of one clip).
- **16:9 strong shapes**: skylines, overhead cups/plates/bowls, dome kettles, vertical overhead tracks, straight empty roads, full moons on dark sky, calm sea horizons, softly blurred typing phones, dark-room faces lit by phones, waiting tables.
- **9:16 strong shapes**: horizons, aligned mirror water reflections, matched-diameter overhead plates/tables centered near `x = 0.50`, and faces cut cleanly across the nose bridge (eyes above, nose tip and lips below).

Important **Plastic checks** before building:
1. Run **`ffprobe`** on every downloaded clip — Pexels API metadata can report `1080x1920` for files that are actually `720x1280`.
2. **Design pixels**: Plastic `transform` `x`/`y` use **design pixels (`1/1080` of frame height)**. On `1080x1920`, `designPx = realPx * (1080 / 1920)` (`1 design px = 1.7778 real px`).
3. **Zero-drift seams**: For unrotated clips, crop exact percentages to `x = W/2` (`y = H/2` in 9:16) and swap `crop.left`/`crop.right` when `stretch={{x:-1,y:1}}` flips horizontally. Better yet, place canvas-locked half-frame alpha **`trackMatte`** items on a `mattes` track (`matte-A` / `matte-B`) for **any** clip that rotates, zooms, or keyframes — the seam stays dead straight forever.
4. **Privacy & brands**: Check every clip for logos, maker marks, or readable private chat text; apply `gaussianBlur` or replace.
5. **960 px guide sheet**: Render every pair with a thin guide line over the matching edge at first, middle, and last frame. Grade **1 to 10** and drop/replace everything under **8**. Save grades in `shots.md` and Pexels credits in `work/credits.txt`.

## Scene grammar (fractions of any length D)

| # | Role | From | To | What happens and how it joins | Layer / Template | Editing rules used |
|---|---|---|---|---|---|---|
| 0 | Hook / Open | `0.000` | `0.060` | At **9:16** (`style: "auto"` → `"over-footage"`), live pair 1 plays from frame 0 with large names overlaid inside the safe zone (no black screen, no black bars). At **16:9** (`"on-black"`), tiny tracked names fade in on black. | `opening-names.tsx` | Colour, Hold a shot |
| 1 | Mirror daily (open) | `0.060` | `0.270` | 2 to 4 calm paired moments (e.g. horizon, overhead cup, steaming kettle). Optional `lead-lag` offsets side B by 4 frames so one side answers the other. At 9:16, `slide-open` uses a soft veil (`slideBars: "auto"`) with **no black bars**. | Native `<clip>` + `seam-effect.tsx` (`slide-open`, `lead-lag`) | Beat sync, Match cuts, Colour, Sound bridges |
| 2 | Motion / travel | `0.270` | `0.540` | Faster paired geometry carrying forward motion (e.g. vertical rails, straight road, aligned reflection, full circle). Temperatures start drifting closer. | Native `<clip>` (optional `swap`) | Pacing, Camera, Match cuts, Speed ramps |
| 3 | Hesitation / dialogue | `0.540` | `0.700` | Halves talk across the seam: typing & deleting an unsaid message (`unsaid-text.tsx` pinned to 4 corner points as keyframes), or blurred typing hands cut to matching phone-lit faces. | Native `<clip>` + `unsaid-text.tsx` (optional) | Show click & result, Match cuts, Motion design, Sound bridges |
| 4 | Rule break | `0.700` | `0.800` | Music drops cleanly to silence; one half goes dark & silent while the other waits, then gently reopens. | Native `<clip>` + `seam-effect.tsx` (`rule-break`) | Beat sync, Silence, Sound bridges, Hold a shot |
| 5 | App bridge (optional) | inside `3`–`4` | `~0.08 D` | A real portrait phone capture (`1206x2622`, `assets.screen`) straddles the exact seam, half in each world, with optional tap ripple (`tapAt`, `tapX`, `tapY`). Sized via `CONFIG.phoneWidthRatio` (auto `0.54` on 9:16 inside safe height). | `seam-effect.tsx` (`phone-bridge`) | Show click & result, Motion design, Colour |
| 6 | Reunion | `0.800` | `0.950` | **Split disappears.** Soft `merge` veil + `0.45 s` `dissolve` into one unsplit shared frame; stereo audio collapses to center. | Native `<clip>` + `seam-effect.tsx` (`merge`) | Match cuts, Motion design, Sound bridges, Callbacks, Hold a shot |
| 7 | Close (`<= 2.0 s`) | `0.950` | `1.000` | Optional mark (`markPath` + `markViewBox` or `assets.mark`), `brandName`, and one short `closingText` fade inside the safe zone and ease gently to `bgColor`. | `closing-merge.tsx` | Silence, Callbacks, Hold a shot |

## Motion rules

- **Zero linear eases.** Use `expo-out` (`reveal`, `slide-open`, `phone-bridge` enter), `ease-in-out cubic` (`swap`, `merge`, `phone-bridge` exit, backspace delete), and `ease-out cubic` (`rule-break`, `unsaid-text` send).
- **Speed-adaptive `MotionBlur`.** `samples={8}` (`shutter={120}`) on opening reveal, `samples={12}` (`shutter={150}`) on `phone-bridge`, `samples={16}` (`shutter={180}`) on `slide-open`, `samples={24}` (`shutter={180}`) on `swap`, `1` when resting or in `closing-merge.tsx`.
- **Seam tolerance.** `<= 6 px` error at `1920` wide (`<= 6 px` at `1080` tall in 9:16) across first, middle, and last frame.

## Sound map (fractions of any length D)

No voiceover.
- **Music**: `calm` from `0.00 D` to `0.34 D` (`lowPassKeyframes` opening from `1200 Hz` to `18000 Hz`, rising volume) → `upbeat` from `0.27 D` to `0.70 D` (cuts hard to `0%` right on the rule break) → **silence breath (`0.70 D` to `0.79 D`)** → warm `calm` from `0.79 D` to `1.00 D` (fading to `0%`).
- **Stereo panning**: Side A ambience `pan={-0.85}`, side B ambience `pan={0.85}`, darkened rule-break half muted, all audio collapsing to center (`pan={0}`) on reunion (`0.80 D`).
- **SFX**: `whoosh` (`0.05 D`, center), `click` (typing start, `pan={-0.7}`), `pop` (reply / tap ripple, `pan={0.7}`), soft `hit` (`0.70 D`, `pan={0.5}`), `riser` (`0.77 D` to `0.80 D`, center), warm `ding` (`0.80 D`, center).
- **Master**: `--target-lufs -14 --limiter-ceiling-dbtp -1`.

## Templates

Copy templates from `<project>/recipe/templates/` into `work/`, edit only `CONFIG`, and verify with `plastic code check <file> --width <W> --height <H> --fps <FPS> --duration <D> --sheet <png>`.

| Template | Purpose | Key `CONFIG` fields |
|---|---|---|
| `opening-names.tsx` | Opening labels: **`"over-footage"`** large over live pair 1 at 9:16 (no black screen/bars), **`"on-black"`** at 16:9 (`"auto"` chooses by shape) | `placeA`, `placeB`, `accentA`, `accentB`, `ink`, `bgColor`, `fontFamily`, `orientation`, `style`, `scrimOpacity`, `showEdgeDots`, `duration`, `revealStart`, `revealEnd`, `holdEnd`, `fadeOutEnd` |
| `seam-effect.tsx` | Six seam moves: `slide-open` (`slideBars: "auto"` disables black bars on 9:16), `lead-lag`, `swap`, `phone-bridge` (real `1206x2622` `assets.screen`, active `phoneWidthRatio`, optional `tapAt/tapX/tapY/tapColor`), `rule-break`, `merge` | `mode`, `orientation`, `slideBars`, `bgColor`, `accentA`, `accentB`, `fontFamily`, `darkSide`, `duration`, `moveStart`, `moveDuration`, `holdUntil`, `reopenDuration`, `lagFrames`, `vignetteStrength`, `phoneWidthRatio`, `phoneLabel`, `tapAt`, `tapX`, `tapY`, `tapColor` |
| `unsaid-text.tsx` | Typing → pause → deleting → retyping → sending text on neutral phone cards pinned inside clips with **4 keyframed corner points** (`matrix3d` homography) | `fontFamily`, `orientation`, `duration`, `cardWidth`, `cardHeight`, `borderRadius`, `sides` (`[{theme, accent, draft, final, typeStart..sendDuration, corners}]`) |
| `closing-merge.tsx` | Unified warm bloom + dissolving seam tint + optional **mark** (`markPath` + `markViewBox` or `assets.mark`), **name** (`brandName`), and **one line** (`closingText`) inside 9:16 safe zone | `accentA`, `accentB`, `bgColor`, `ink`, `fontFamily`, `markPath`, `markViewBox`, `markColor`, `markSizeRatio`, `brandName`, `closingText`, `duration`, `seamFadeDuration`, `fadeOutStart`, `fadeOutEnd`, `vignetteStrength`, `warmGlowOpacity` |

## Common failures checklist

- **Black opening or black bars at 9:16**: Never run a solid black screen or `slideBars: "matte"` over live 9:16 hooks. Keep `opening-names.tsx` `style: "auto"` and `seam-effect.tsx` `slideBars: "auto"`.
- **Ignoring `designPx` on 9:16**: Always convert real pixel shifts using `designPx = realPx * (1080 / H)`.
- **Trusting Pexels metadata dimensions**: Always `ffprobe` downloaded clips before computing transforms.
- **Unblurred private text or logos**: Blur phone screen text or replace clips carrying brand marks/mismatched clocks.
- **Closing longer than 2 s or outside safe zone**: Keep branded endings `<= 2.0 s` inside `8%–86%` W and `12%–78%` H.

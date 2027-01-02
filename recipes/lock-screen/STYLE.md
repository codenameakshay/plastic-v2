# Lock screen launch: house style

Read `plastic docs editing-principles` first and lock the five lines in `work/glue.md` before building.

A **~12 s** default launch reel (or **any length** stack film, e.g. 6–17 s; optional 16.9 s long launch via `CONFIG`) built around frosted-glass notifications and accelerating lock-screen swaps. In `launch` mode at `1:1`/`16:9`, two light pills open on a drifting woven or plain ground; at `9:16` (or `startWithPhone: true`), the screen starts immediately and the first pill lands within `0.4 s`. The beat drop snaps into a generic lock screen with streak-free lens bending, swapping wallpapers, 16+ clock styles, photo-matched colours, and neutral widgets while one dark frosted pill stays locked and changes copy once. After a `0.38 s` silence breath, **the last pill expands from its exact screen position into the calm end card (`<= 2.0 s`)**.

In **`mode: "stack"`**, a multi-sender group chat becomes a film: pure-function-of-time spring rows, clean fade past 4 pills, per-message wallpaper/clock/`clockTime`/widget swaps, `silent: true` time-jump beats without a pill, round person avatars or initials, `kind: "app"` push icons, 1–2 line balanced copy with optional bold right-aligned `amount`, optional `hero: true` locked pill, and optional `run: { from, frames, endAt?, endBeforeMsg? }` fast-cut flash. At `9:16`, `frame: "auto"` defaults to **`"full"`** (no phone outline or ground; safe area 8%–86% width, 12%–78% height).

## Format

| Thing | Value |
|---|---|
| Frame | `1080x1080` (`1:1`), `1080x1920` (`9:16`), or `1920x1080` (`16:9`) via `unit = Math.min(width, height)`. |
| Frame mode | `CONFIG.frame`: `"auto"` (`"full"` for `9:16` stack, `"phone"` otherwise), `"phone"`, or `"full"`. |
| Ground | `CONFIG.bgPattern`: `"grid"` (drifting woven tiles) or `"plain"`; toggle radial vignette with `CONFIG.bgGlow`. |
| Frame rate & length | Any `<FPS>` (30 fps default), `12.0 s` default launch (`<= 2.0 s` ending), any length for stack films (match `endCardAt`, `taglineAt`, `markAt`, `duration` to your last message). |
| Export | H.264, `--size <WxH> --fps <FPS> --bitrate 12 --target-lufs -14 --limiter-ceiling-dbtp -1` (add `--code-workers 1` on low-memory machines). |

## Type and colour

One deep canvas colour (`CONFIG.bgColor`, default `#0e0629`) and one brand accent (`CONFIG.accent`, default `#6D4AFF`). Woven tile shades (when `bgPattern: "grid"`), glow, icon gradient, and end-card shadow derive from those two hex values. Inside the lock screen, every clock and widget pulls its colour from its wallpaper photo.

Never copy a real phone brand's notch, dynamic island, home bar, carrier icons, third-party app icons, or store badges.

Use an already-installed local brand font directly by its family name in `CONFIG.uiFont` / `CONFIG.wordmarkFont`. Only install the Google Fonts for the clock styles you actually use:
```sh
plastic fonts install "Plus Jakarta Sans" --styles 400,500,600,700,800
plastic fonts install "Inter" --styles 100,200,300,400,500,600,700,900
plastic fonts install "Unbounded" --styles 700,900
plastic fonts install "Archivo Black" --styles 400
plastic fonts install "Bebas Neue" --styles 400
plastic fonts install "Anton" --styles 400
plastic fonts install "Space Grotesk" --styles 500,700
plastic fonts install "Fraunces" --styles 600,700
plastic fonts install "Silkscreen" --styles 400,700
plastic fonts install "Caveat" --styles 600,700
plastic fonts install "Playfair Display" --styles 400,700
plastic fonts install "Bungee" --styles 400
plastic fonts install "Orbitron" --styles 700,900
plastic fonts install "Cinzel" --styles 600,700
plastic fonts install "Fredoka" --styles 600,700
plastic fonts install "JetBrains Mono" --styles 400,700
plastic fonts install "Pacifico" --styles 400
plastic fonts install "Syne" --styles 700,800
```

## Pictures: stock only

Search Pexels with `--aspect tall` for `9:16` reels:
- **Launch mode:** 16 to 23 unique portrait photos (no duplicates, no logos, no readable neon signage).
- **Stack mode:** 4 to 10 unique portrait photos (plus optional `runLooks`), and square headshots (`256x256`) for round sender avatars.
- Crops of real app screens can be passed as `photo` thumbnails inside notifications (rendered as clean rounded cards).
- Resize photos to `900x1600` JPEG (quality ~88) so total assets stay well under Plastic's 32 MiB per-graphic limit.
- For behind-the-subject clocks (`clock: "behind"`), bind a transparent cutout PNG as `fgAsset` (`plastic media cutout <photo.jpg> --subject object -o <photo_fg.png>`).
- Keep all credits in `work/credits.txt`.

## Clock styles & neutral widgets

`poster`, `behind` (`fgAsset`), `outline`, `thin`, `stackedSerif` (centered single-line automatically in stack mode), `fatWide`, `pixel`, `script`, `stackedBold`, `italicSerif`, `stencil`, `scifi`, `roman`, `rounded`, `mono`, `brush`, `wide`, `dualWeight`, `outlineStacked`, `editorialRight`, `fatHold`.

Widgets: `"rings"`, `"weather"`, `"calendar"`, `"audio"`, `"stats"`, or `"none"`.

## Scene grammar (fractions of default launch length D = 12.00 s)

| # | Scene | From | To | Dur (s) | What happens | Template | Editing rules used |
|---|---|---|---|---|---|---|---|
| 1 | Opening pills | `0.000` | `0.172` | `2.07` | Two light frosted pills pop on the deep ground (skipped on `9:16` or `startWithPhone: true`, where the screen starts immediately and the first pill lands within `0.4 s`). | `lock-screen.tsx` | Beat sync, Colour, Sound bridges |
| 2 | Lock-screen montage | `0.172` | `0.833` | `7.93` | Generic lock screen snaps in with streak-free concave lens bend; wallpapers, clock styles, and widgets accelerate and ease out. Locked pill swaps copy once at `copySwapIndex`. `0.38 s` silence breath before the end. | `lock-screen.tsx` | Pacing, Beat sync, Camera, Match cuts, Speed ramps, Colour, Rhythm, Sound bridges |
| 3 | Pill-morph end card | `0.833` | `1.000` | `2.00` | Last locked pill expands smoothly from its exact scaled screen position (cross-dissolving frosted fill into the backdrop) into `brandName`, one-line `tagline`, and `markPath`. | `lock-screen.tsx` / `end-card.tsx` | Motion design, Silence, Callbacks, Hold a shot |

*(Long launch cut: set `pill2At: 50/30, dropAt: 92/30, endCardAt: 301/30, taglineAt: 345/30, markAt: 405/30, duration: 507/30` for ~16.9 s. These times and `cutFrame` count 1/30 s at every project frame rate.)*

## Motion rules (with numbers)

- **Zero linear motion.** Pills arrive with underdamped springs (`freq = 18–22`, `damp = 0.62–0.68`). Pill morph uses `easeInOutCubic` over `0.34 s` with `0.22 s` fill cross-dissolve and `0.28 s` underlying screen fade-out.
- **Exact morph origin.** Both modes compute `endPillScreenW/H/Cy` from `endScale` and `transformOriginY`, so the end card grows straight out of the visible hero/locked pill with zero vertical jump.
- **Pure-function spring stack (`mode: "stack"`).** Non-hero messages shift by `-sum(springPop(t - m.at, 18, 0.72)) * rowStep` across newer visible messages (plus any later `hero` pill). `silent: true` entries change the world without rendering a pill or pushing rows. Older pills shrink/fade cleanly from `rowsAbove > 2.2` to `0` by `2.95`.
- **9:16 safe area.** In `frame: "full"` stack mode, `camScale` gently pushes `1.00 → 1.024`, pills stay `78%` wide, and the bottom hero pill sits at `bottom: 22%` (inside `8%–86%` width and `12%–78%` height).
- **Streak-free GLSL lens bend.** Use shipped `templates/lens-fx.glsl` (`zoomFit` + mirror-fold clamp `[0.002, 0.998]`) and `templates/timeline.example.tsx` (`controls`, `params`, `paramKeyframes`).
- **Marks & copy.** `CONFIG.markViewBox` accepts any full viewBox string (e.g. `"0 0 140 80"`) with `preserveAspectRatio="xMidYMid meet"`. Set `kind: "app"` on any non-brand app push notification so it keeps the brand icon instead of falling back to a letter circle. Long copy with `amount` uses `textWrap: "balance"` and slightly smaller body size.

## Sound map

- **Music bed:** `plastic music <project> upbeat --bpm 150` (launch) or `--bpm 120` (stack) first, or `plastic stock "<mood>" --audio --category music`.
- **Silence drop before end card:** Split the music `<audio>` track into two clips leaving a `0.35–0.40 s` gap right before `endCardAt` (shown in `templates/timeline.example.tsx`), or shape with `ffmpeg -af "volume=enable='between(t,9.62,10.0)':volume=0"`.
- **Chimes & haptics:** Two-tone chime on each pill, sub-kick slam on `dropAt`, haptic thud per wallpaper cut/swap, warm resolving chord for the `<= 2.0 s` ending.
- **Master:** `--target-lufs -14 --limiter-ceiling-dbtp -1`.

## Templates

All files live in `<project>/recipe/templates/`:
- `lock-screen.tsx` — main reel (`launch` or `stack` mode).
- `end-card.tsx` — standalone matching end card.
- `lens-fx.glsl` — streak-free optical lens pinch, RGB edge fringe, and anti-banding grain shader.
- `timeline.example.tsx` — ready-to-adapt Plastic timeline JSX with shader `controls`, `params`, `paramKeyframes`, `codeComposition.assets`, and split-audio silence drop.

Check before exporting:
```sh
plastic code check work/lock-screen.tsx --width 1080 --height 1080 --fps <FPS> --duration 12.0 --at 0.4,1.4,2.4,4.8,6.5,8.2,10.2,11.4 --sheet work/check_sq.jpg
plastic code check work/lock-screen.tsx --width 1080 --height 1920 --fps <FPS> --duration 12.0 --at 0.35,2.0,4.0,6.0,8.0,10.2,11.4 --sheet work/check_vert.jpg
```

## Common failures checklist

- **Bottom-edge pixel streaks:** Always use shipped `lens-fx.glsl` (`zoomFit` + mirror-fold clamp).
- **End card jumping away from the hero pill:** Always keep `endScale` + `originY` in `endPillScreenCy`, not unscaled coordinates.
- **Run clobbering later wallpapers:** Always set `run.endAt` or `run.endBeforeMsg`.
- **App push showing a letter initial:** Set `kind: "app"` (and optional `appIcon`) on non-brand app push titles.
- **Dead gap at the end of stack mode:** Always update `endCardAt`, `taglineAt`, `markAt`, and `duration` together whenever changing `stackMessages`.
- **Old pills lingering behind bright skies:** Keep the `rowsAbove > 2.2` fade ramp intact.
- **Real phone chrome or store badges:** Keep the lock screen generic and icons from `CONFIG.markPath`, `assets.icon`, or Pexels avatars.
- **Assets over 32 MiB:** Resize photos to `900x1600` JPEG and avatars to `256x256` JPEG.

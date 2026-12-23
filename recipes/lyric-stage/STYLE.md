# Lyric Stage: house style

Read `plastic docs editing-principles` first and lock the five lines in `work/glue.md` before cutting.

A 35–42.4 s high-energy performance lyric reel where every section of the song lives inside its own lit stage set, and the words behave like real physical objects in that room: a backlit cinema letter board that clacks word-by-word, cut-out ransom letters popping onto white, tall vertical ceiling banners dropping behind a performer, glossy puffy vinyl stickers bouncing around a neon dancer, expressive brush calligraphy behind a rooftop dancer, an ultra-condensed stacked title over a glowing full moon, bold street-tag callouts with a whip-pan and freeze-frame, and gigantic 3D beveled chrome letters lit by car headlights. Words land on exact sung or beaten syllables, sit BEHIND the performer at least half of the time, stay readable on every beat, and share the room's light, grain, and haze with the performer.

## Format

| Thing | Value |
|---|---|
| Frame | `1920x1080` (16:9) or `1080x1920` (9:16, first-class). Every template adapts cleanly via `isPortrait = height > width` and `unit = Math.min(width, height)` with phone-safe margins. |
| Frame rate & length | `30 fps`, `35–42.4 s` (reference length `42.367 s`, `1271 frames`). Cut on exact full-precision `frame / 30` boundaries. |
| Layering rule | Place lettering BEHIND the cut-out performer (`matte: true`) in at least 50% of scenes (`cinema-board`, `drop-banners`, `puffy-stickers` hero-behind & back stickers, `brush-behind`, `moon-condensed`, `garage-tags` center-slam, scatter-tags & whip-word). |
| Export | H.264, `--fps 30 --bitrate 12`, stereo 48 kHz, `--target-lufs -14 --limiter-ceiling-dbtp -1`. |

## Compositing, skin, framing, and readability rules (Rules 1–4)

Every performer template must follow all four rules below so singers look physically planted in the set and every word reads cleanly:

1. **People stand in the set, never stickers.** Never draw a colored glow (`drop-shadow`) around a cut-out person. Instead:
   - **Shrink & soften the matte**: apply an SVG `<filter>` with `<feMorphology in="SourceAlpha" operator="erode" radius="1.5" />` (1–2 px choke to kill edge halos) followed by `<feGaussianBlur stdDeviation="0.9" />` (~1 px feather).
   - **Take light from the set strictly inside the matte**: derive a directional rim wrap by inverting `softAlpha`, blurring (`stdDeviation="14–16"`), offsetting toward the set's key light, flooding with the set's light color, and clipping with `feComposite operator="in" in2="softAlpha"`; layer a soft directional `<linearGradient>` of the set's color clipped by an eroded+softened `<mask>` (`mix-blend-mode: soft-light`) so zero light spills outside the silhouette.
   - **Match black level, sharpness, and grain**: lift shadows via `<feComponentTransfer>` (`intercept: 0.012–0.036`) to match the room's shadow floor, and apply one subtle unified film-grain pass (`feTurbulence` + `feColorMatrix saturate=0`, `opacity: 0.045–0.05`, `mix-blend-mode: overlay`, skipped during `<MotionBlur>`) across the entire composited frame (set + lettering + person).
   - **Foreground set haze**: let a soft atmospheric bloom/mist of the set's light pass **in front** of the performer (`zIndex` above the person, `mix-blend-mode: screen`).
   - **Contact shadow**: whenever feet or a floor are visible (`showFloorShadow: true`), place a soft dark elliptical floor contact shadow (`zIndex` just behind the performer) right beneath the shoes.
2. **Never show the edge of the source footage.** A cut-out may only be cut by the edge of our composition frame, never in mid-air.
   - For close-ups and medium shots where hair, sleeves, or shoulders touch any source edge (`edgeSafe: "cover"`), size the image to cover the viewport (`scale >= 1.0`, `scale >= 1 + 2 * |performerX|`) and clamp `imgX <= 0`, `imgX + imgW >= width`, `imgY <= 0`, `imgY + imgH >= height`.
   - For full-figure shots (`edgeSafe: "full-figure"`), use head-to-toe clips with open background margin around the head, hands, and sides so scaling/positioning onto the floor never exposes a flat crop edge.
3. **Natural skin color & well-lit faces.** Never apply `hue-rotate(...)` or heavy `sepia(...)` to a person, and reject source clips bathed in heavy green or muddy dark lighting. Keep skin of every tone natural under the set's light, and brighten dark faces cleanly (`slope: 1.04–1.12`, `intercept: 0.020–0.030`) so the eyes are always readable.
4. **Every behind-person word must be readable.** Keep behind-subject depth, but a person may cover **at most two letters** of a word (or **at most 25%** of its width), and every word must be readable for **at least half of its time**:
   - Split 2-word lines cleanly to the left and right of the performer (`splitAroundPerformer: true` on `cinema-board`, automatic left/right split on `puffy-stickers` `hero-behind` and `brush-behind` `bold-block`).
   - Place the performer slightly off-center (`performerX: ±0.14..0.16`) while the brush/moon/slam word sits cleanly in the open side, or glide the word out from behind the performer within its beat.
   - Raise overhead boards (`cinema-board`) above the head/shoulders so hands or hair graze only the bottom edge.

## Type and colour

Each set owns one palette and one lettering family. Every accent tint, glow, rim highlight, and chrome bevel derives from `CONFIG.accent` via `color-mix(in srgb, ...)` so re-theming for any mood or brand changes one value per template. Keep every set well lit (`brightness 0.72–0.92`, gentle vignette `<= 0.42`) so the diner, rooftop, and garage are unmistakably recognizable at a glance — never crushed to black.

| Set / World | Font | Size (% of `min(W, H)`) | Colour & Lighting |
|---|---|---|---|
| Retro diner cinema board | `Oswald` 700 | 4.8–9.2% (auto-fit) | Charcoal tiles `#14161A` on cool backlit acrylic `#EEF4FC`; warm lit diner booths (`brightness 0.84`), amber key `CONFIG.accent` (`#E8A65D`) |
| Ransom title on white | `Archivo Black`, `Playfair Display` 900, `Oswald` 700, `Fredoka` 700, `Rubik` 900 | 11–13.5% (auto-fit) | Crisp `#FFFFFF` studio canvas; cut-out paper blocks derived from `CONFIG.accent` (`#D92638`) + gold, navy, ink |
| Grand hall drop banners & slips | `Anton` 400 / `Oswald` 700 | Stacked 13% per glyph; slips 3.4% | Matte black `#131416` on cream canvas `#F2EFE8`; warm champagne chandelier `CONFIG.accent` (`#E5C384`) |
| Neon arcade puffy stickers | `Rubik` 900 / `Fredoka` 700 | Scatter 10.8–13.2%; hero-behind 16.5–17.2% | Glossy white fill, dark vinyl stroke `#18111E`, neon outer aura `CONFIG.accent` (`#FF5EB8`) + cyan rim `#38BDF8` |
| Moonlit rooftop brush & serif | `Kaushan Script` 400, `Permanent Marker` 400, `Playfair Display` 900 | Wide 22–29%; block 24–30%; script 10–11.5%; flash 28–30% | Luminous white `#F8FAFC` over clearly lit blue-hour rooftop skyline (`brightness 0.88`), moonlight `CONFIG.accent` (`#7CB8FF`), warm bulbs `#FDE68A` |
| Moon ultra-condensed stack | `Anton` 400 (`scaleX(0.78) scaleY(1.14)`) | 12–21% per line (auto-fit) | Pure white `#FFFFFF` with deep shadow over procedural cratered moon & lit skyline (`CONFIG.accent` `#93C5FD`) |
| Garage street tags & whip | `Archivo Black` 400 | Tags 8.8–9.5%; slam/stomp 16.5–18.5%; whip 20–24% | Pure white `#FFFFFF` with thick `#111216` stroke over clearly lit concrete garage (`brightness 0.92`) + red lamps `CONFIG.accent` (`#E11D2E`) |
| Chrome headlight finale | `Archivo Black` 400 | 30–33% (auto-fit) | 3D beveled metallic gradient from `CONFIG.accent` (`#E6202C`) + silver-gold specular rim + warm headlight flare `#FFD684` over visible garage pillars (`brightness 0.72`) |

Install all required Google Fonts before rendering:
```sh
plastic fonts install "Oswald"
plastic fonts install "Anton"
plastic fonts install "Archivo Black"
plastic fonts install "Rubik"
plastic fonts install "Fredoka"
plastic fonts install "Permanent Marker"
plastic fonts install "Kaushan Script"
plastic fonts install "Playfair Display"
plastic fonts install "Inter"
```

## Performers and sets (stock only)

Use real stock video and photos from Pexels via `plastic stock` only. Never use AI-generated images or video, never reuse one video clip twice across different sets, and check every photo and clip at full size to reject brand logos, store signs, or car badges.
- **Performers (choosing clips that cut out cleanly)**: At least six distinct solo dancers or performers from Pexels video (`--video`) who actively dance, turn, point, or sing to the camera — never standing still or stiffly posing. Include **full-figure head-to-toe dancing performers in at least three sets** standing on a real floor or rooftop ledge with a contact shadow (never floating on air or on a small tabletop). Cut out via `matte: true` on the `performer` code asset (`{ src: "<id>", in: <s_in>, loop: true, matte: true }`). To ensure solid, unbroken Apple Vision mattes on every frame, pick clips with:
  - the **whole figure clearly inside the frame** (large enough to read clearly, never tiny/distant);
  - a **plain, uniform background** (no stools, light stands, or busy props behind the body);
  - **clothes that contrast clearly with the background** (never black pants on a black studio, white pants on a white wall, or beige on white);
  - **no heavy motion blur at the hands** and no sheer flowing tulle that turns semi-transparent;
  - natural lighting (reject green or muddy monochrome light that ruins skin tone).
- **Mandatory per-frame matte check**: Before placing or exporting, run `plastic media matte <project> <media> --from <in> --to <out> -o <matte.mp4>` on every used performer range and scan every source frame for area jumps (`> 20%` frame-to-frame), lower-edge jumps up (`> 8%` of frame height — missing legs), and large interior semi-transparent parts (`alpha` in `40..215`). Inspect a contact sheet of any flagged frames and replace or re-trim any clip with broken cutouts until the scan is clean.
- **Sets**: Six distinct stock places (retro diner booths, grand marble lobby, golden chandelier corridor, dark neon corridor/arcade, blue-hour night rooftop skyline with solid rooftop parapet/terrace deck in full-figure shots, concrete underground garage) lit clearly so every room is known at a glance, plus each template's own light, props, moon, and headlight beams.
- **Freeze pose**: Grab one frame from the garage performer (`plastic media grab` or `ffmpeg`) and cut it out with `plastic media cutout` (`performerFreeze` asset) so the `strut-freeze` beat locks cleanly on a single pose.
- Save every credit line in `work/credits.txt`.

## Scene grammar (fractions of reel length D = 42.367 s)

Every cut lands on an exact 30 fps frame boundary (`frame / 30`). Behind-subject scenes are marked `(BEHIND)`.

| # | From | To | Dur (s) | Set & Action | Template & Mode | Editing rules used |
|---|---|---|---|---|---|---|
| S01 | 0.0000 | 0.0551 | 2.333 | Wide diner: backlit cinema board clacks opening line **(BEHIND)** full-figure dancer on floor | `cinema-board.tsx` (`wide`, full-figure) | 2 Beat sync, 4 Camera push, 8 Colour |
| S02 | 0.0551 | 0.1101 | 2.333 | Close-up diner: singer at mic between split marquee words + badge **(BEHIND)** | `cinema-board.tsx` (`closeup`, split) | 2 Beat sync, 4 Camera, 5 Match position |
| S03 | 0.1101 | 0.1519 | 1.767 | Medium diner: dancing arms raised under high backlit board **(BEHIND)** | `cinema-board.tsx` (`medium`) | 2 Beat sync, 10 Rhythm |
| S04 | 0.1519 | 0.2423 | 3.833 | Studio white: ransom letters pop in, 4 performer cards rise, cursor clicks card 4 & zooms full-frame | `ransom-title.tsx` (`showCards: true`) | 2 Beat sync, 3 Click->result, 6 Carry motion |
| S05 | 0.2423 | 0.3163 | 3.133 | Grand marble hall: 3 tall vertical banners drop from ceiling on beats **(BEHIND)** performer | `drop-banners.tsx` (`banners`) | 2 Beat sync, 4 Camera push, 7 Motion design |
| S06 | 0.3163 | 0.3753 | 2.500 | Golden chandelier corridor: natural-lit spinning dancer breather push-in | `drop-banners.tsx` (`hall-breather`) | 1 Pacing breather, 4 Camera push, 8 Colour, 14 J-cut vocal lead-in |
| S07 | 0.3753 | 0.4028 | 1.167 | Golden corridor: 20 printed word slips tumble across spinning dancer | `drop-banners.tsx` (`falling-slips`) | 6 Speed/motion carry, 10 Rhythm, 14 J-cut |
| S08 | 0.4028 | 0.4445 | 1.767 | Neon arcade wide: 3 puffy sticker syllables bounce around full-figure dancer **(MIXED BEHIND)** | `puffy-stickers.tsx` (`scatter`, full-figure) | 2 Beat sync, 8 Colour, 10 Rhythm |
| S09 | 0.4445 | 0.4980 | 2.267 | Neon dance pad: sneakers stepping on beat with pad pulse | `puffy-stickers.tsx` (`feet-beat`) | 1 Pacing, 2 Beat sync, 10 Rhythm |
| S10 | 0.4980 | 0.5319 | 1.433 | Neon close-up: 5 tilted puffy stickers pop around expressive pointing singer **(MIXED BEHIND)** | `puffy-stickers.tsx` (`scatter`) | 2 Beat sync, 10 Rhythm |
| S11 | 0.5319 | 0.5767 | 1.900 | Neon wide spin: 4 puffy stickers orbit full-figure dancer **(MIXED BEHIND)** | `puffy-stickers.tsx` (`scatter`, full-figure) | 2 Beat sync, 4 Camera |
| S12 | 0.5767 | 0.6105 | 1.433 | Neon close-up: huge 2-line puffy wall split cleanly left/right **(BEHIND)** pointing singer | `puffy-stickers.tsx` (`hero-behind`) | 2 Beat sync, 13 Hold big word |
| S13 | 0.6105 | 0.6168 | 0.267 | Night moon flash: 8-frame split giant white editorial serif **(BEHIND)** dancer over full moon | `moon-condensed.tsx` (`serif-flash`) | 2 Beat sync, 5 Match cut |
| S14 | 0.6168 | 0.6751 | 2.467 | Night rooftop medium: expressive brush words glide left **(BEHIND)** right-offset dancer | `brush-behind.tsx` (`wide-behind`) | 2 Beat sync, 8 Colour, 13 Hold |
| S15 | 0.6751 | 0.7301 | 2.333 | Wide lit rooftop + string lights: chunky brush-block words split **(BEHIND)** full-figure dancer | `brush-behind.tsx` (`bold-block`, full-figure) | 2 Beat sync, 4 Pull-back scale, 8 Colour |
| S16 | 0.7301 | 0.7828 | 2.233 | Rooftop night: spinning dancer left, delicate glowing calligraphy floats upper right | `brush-behind.tsx` (`float-script`) | 1 Pacing, 8 Colour |
| S17 | 0.7828 | 0.7978 | 0.633 | Giant glowing cratered full moon: ultra-condensed stacked title left **(BEHIND)** right-offset dancer | `moon-condensed.tsx` (`moon-stack`) | 2 Beat sync, 4 Camera, 11 Sound bridge, 13 Hold |
| S18 | 0.7978 | 0.8167 | 0.800 | Concrete garage wide: bold outlined 2-line slam left **(BEHIND)** full-figure dancer over headlights | `garage-tags.tsx` (`center-slam`, full-figure) | 2 Beat sync, 8 Colour |
| S19 | 0.8167 | 0.8757 | 2.500 | Concrete garage close-up: angled street-tag words flank dancer **(BEHIND)** | `garage-tags.tsx` (`scatter-tags`) | 2 Beat sync, 10 Rhythm |
| S20 | 0.8757 | 0.8875 | 0.500 | Garage wall whip-pan: giant outlined word streaks right-to-left **(BEHIND)** full-figure dancer | `garage-tags.tsx` (`whip-word`, full-figure) | 6 Carry motion, 11 Sound bridge |
| S21 | 0.8875 | 0.9355 | 2.033 | Garage medium: chunky outlined word slams + 15-frame crisp **freeze-frame** | `garage-tags.tsx` (`strut-freeze`) | 2 Beat sync, 13 Hold/freeze |
| S22 | 0.9355 | 0.9583 | 0.967 | Lit concrete garage silhouette: twin car headlights flare bright during **0.45 s silence drop** | `chrome-headlights.tsx` (`headlights-build`, full-figure) | 9 Silence before reveal, 4 Push-in |
| S23 | 0.9583 | 1.0000 | 1.767 | Blazing headlights finale: huge 3D beveled chrome words swap on beat, then kinetic zoom-streak exit | `chrome-headlights.tsx` (`chrome-finale`, full-figure) | 2 Beat sync, 7 Motion design, 11 Sound bridge, 12 Callback |

## Motion rules

- **Beat-locked arrivals**: Every word reveal lands squarely on a beat (`0.40 s` grid at 150 BPM). Mechanical clacks snap in `0.11 s` (`3–4` frames); bouncy stickers and tags use `back-out` overshoot (`c1 = 2.0–2.2`) over `0.22–0.24 s`; tall banners drop with fast `expo-out` (`0.30 s`) plus damped `1.6°` pendulum cloth sway.
- **No dead frames**: Every scene carries continuous subtle camera drift (`4–10%` push-in or gentle beat-synced pulse), except the intentional `0.50 s` (`15`-frame) freeze-frame pose in S21 (`strut-freeze`).
- **Real `MotionBlur` only on fast moves**: Enable `MotionBlur` (`shutter={180}`) only during rapid motion — card zoom (`samples={22}`), falling banners (`samples={14}`), falling slips (`samples={10}`), horizontal whip-pan (`samples={14}`), and the closing zoom-streak exit (`samples={12}`, keeping `scale <= 1.5x` inside `<MotionBlur>` so software rasterization stays fast). Set `shutter={0}`, `samples={1}` at rest and skip film-grain SVG filters while `MotionBlur` is active.
- **Hard cuts on the beat**: Zero slow crossfades; carry energy across cuts with whip-pans, card zooms, and matching performer centerlines.

## Sound map

- **Original rhythmic vocals (exact screen-to-speech match)**: Write 30–45 original, clean, playful words (never borrow any lyric word from an existing song) and generate them with `plastic voice --engine elevenlabs` (speech only, `<= 500` characters total). Run `plastic audio compress <project> <voice-id> --replace` on each take, read exact word timings with `plastic audio transcribe <project> <media> --format words`, and chop phrases onto the exact beat so **every word shown on screen is spoken verbatim**.
- **Layered music + drums**: Start with `plastic music` (`upbeat`, `calm`, `tense` matched to BPM across acts) layered with a punchy 150 BPM kick/snare/hat/sub-bass arrangement; or try `plastic stock "<mood> pop beat" --audio --category music` as an alternative (often rate-limited with 429).
- **Set-native SFX**: Mechanical tile clacks on diner letters, crisp mouse click + rising whoosh on the ransom card picker, heavy low thuds on banner drops, bubbly pops on puffy stickers, directional panned whoosh on the garage whip-pan, crisp camera shutter snap on the freeze-frame, and deep sub-drops on the chrome finale words.
- **Silence drop before finale**: Cut music and drums cleanly for `0.45 s` (`40.15–40.60 s` in the 42.367 s cut) right before the chrome headlight drop.
- **Master**: Export with `--target-lufs -14 --limiter-ceiling-dbtp -1`.

## Templates (8 standalone reusable lettering modules)

Copy any template from `<project>/recipe/templates/` into `work/`, edit only its `CONFIG` block, and verify each template alone with a **3-letter word**, a **12-letter word**, and in **9:16** (`1080x1920`) using `plastic code check <file> --width <W> --height <H> --fps 30 --duration <D> --sheet <png>`. Every template auto-fits 3-letter to 14-letter words cleanly without clipping and draws a clean styled set even if stock assets are omitted.

| Template | Modes | Key `CONFIG` fields | Assets |
|---|---|---|---|
| `cinema-board.tsx` | `wide`, `closeup`, `medium` | `framing`, `accent`, `boardGlow`, `inkColor`, `cues`, `badge`, `badgeAt`, `splitAroundPerformer`, `leftOfPerformer`, `edgeSafe`, `showFloorShadow`, `floorShadowY`, `performerScale`, `performerX`, `performerY`, `performerAlignY`, `duration` | `set`, `performer` (`matte: true`) |
| `ransom-title.tsx` | title-only (`showCards: false`) or 4-card zoom (`showCards: true`) | `bg`, `accent`, `lines`, `startAt`, `letterStep`, `showCards`, `cardsAt`, `clickAt`, `zoomStart`, `zoomEnd`, `pickIndex`, `cardLabels`, `duration` | `card1`..`card4` (optional) |
| `drop-banners.tsx` | `banners`, `hall-breather`, `falling-slips` | `mode`, `accent`, `bannerBg`, `bannerInk`, `word`, `bannerCount`, `dropTimes`, `slipWord`, `slipCount`, `edgeSafe`, `showFloorShadow`, `floorShadowY`, `performerScale`, `performerX`, `performerY`, `duration` | `set`, `performer` (`matte: true`) |
| `puffy-stickers.tsx` | `scatter`, `feet-beat`, `hero-behind` | `mode`, `accent`, `secondaryAccent`, `stickers`, `heroLines`, `heroPopAt`, `beatInterval`, `edgeSafe`, `showFloorShadow`, `floorShadowY`, `performerScale`, `performerX`, `performerY`, `duration` | `set`, `performer` (`matte: true`, unmatted in `feet-beat`) |
| `brush-behind.tsx` | `wide-behind`, `bold-block`, `float-script` | `mode`, `accent`, `warmBulb`, `inkColor`, `cues`, `floatLines`, `showStringLights`, `showCornerMoon`, `edgeSafe`, `showFloorShadow`, `floorShadowY`, `performerScale`, `performerX`, `performerY`, `duration` | `set`, `performer` (`matte: true`) |
| `moon-condensed.tsx` | `moon-stack`, `serif-flash` | `mode`, `accent`, `warmBulb`, `inkColor`, `lines`, `flashWord`, `edgeSafe`, `performerScale`, `performerX`, `performerY`, `duration` | `set`, `performer` (`matte: true`) |
| `garage-tags.tsx` | `center-slam`, `scatter-tags`, `whip-word`, `strut-freeze` | `mode`, `accent`, `headlightColor`, `inkColor`, `strokeColor`, `slamLines`, `slamAt`, `tags`, `whipWord`, `strutWord`, `strutAt`, `freezeStart`, `freezeEnd`, `edgeSafe`, `showFloorShadow`, `floorShadowY`, `performerScale`, `performerX`, `performerY`, `duration` | `set`, `performer` (`matte: true`), `performerFreeze` (optional still cutout) |
| `chrome-headlights.tsx` | `headlights-build`, `chrome-finale` | `mode`, `accent`, `headlightColor`, `cues`, `exitStart`, `edgeSafe`, `showFloorShadow`, `floorShadowY`, `performerScale`, `performerX`, `performerY`, `duration` | `set`, `performer` (`matte: true`) |

## Common failures checklist

- **Broken, see-through, or floating cutouts**: Always run a per-frame matte scan (`plastic media matte`) across every used source window before export; reject dark-on-dark, white-on-white, or stool-sitting clips that drop legs or leave gray semi-transparent blocks; give every full-figure dancer a real floor or roof ledge with a contact shadow (or frame waist/thighs-up anchored cleanly to the bottom edge).
- **Sticker glow around cut-out people**: Never use CSS `drop-shadow` on a performer. Always erode (`1.5 px`) + soften (`0.9 px`) the matte, keep set light-wrap strictly inside the matte, add foreground haze, match grain, and ground feet with a contact shadow.
- **Flat clipped hair or sleeves in mid-air**: Never scale `< 1.0` or shift a close-up downward when the subject touches the source video's top/side edges. Use `edgeSafe: "cover"` clamping for close-ups/mediums and head-to-toe `edgeSafe: "full-figure"` clips for floor-standing wide shots.
- **Green, gray, or muddy dark skin**: Never apply `hue-rotate` or heavy `sepia` to a person; reject green-lit or eyes-closed stock clips; lift shadows cleanly so eyes read clearly.
- **Unreadable middle-blocked words**: Never hide more than 2 letters (or 25%) of a word behind a body. Split 2-word lines around the person, offset the performer (`performerX: ±0.15`), or slide the word clear within its beat.
- **Sets crushed to black**: Keep diner, rooftop, and garage sets bright enough (`brightness 0.72–0.92`, gentle vignette) that every room is recognized instantly.
- **Static or posing performers**: Use clips where performers actively dance, turn, point, or sing to camera, with full-figure dancers in at least three sets.
- **Visible logos, store signs, or car badges**: Open every stock photo and video at full resolution before placing; swap out any logo, sign, or car emblem.
- **Clipped long words or tiny phone text at 9:16**: Always test every template alone with a 3-letter word, a 12-letter word, and in 9:16 (`1080x1920`).
- **Frame rounding gaps or `MotionBlur` timeouts**: Write timeline `start`/`end` as 9-decimal `frame / 30`, pass mid-frame `(frame + 0.5) / 30` to `plastic look --at`, and keep `samples <= 14` on full-screen moves (up to `22` on card zoom) with `scale <= 1.5x` inside `<MotionBlur>`.

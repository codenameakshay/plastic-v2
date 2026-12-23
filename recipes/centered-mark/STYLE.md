# Centered mark brand reel: house style

Read `plastic docs editing-principles` first and lock the five lines in `work/glue.md` before cutting.

A 7.03 s high-energy brand reel where the brand mark stays pinned at the exact pixel center of every frame at a constant size while 29 graphic and photographic worlds flash around it on a hard, decelerating geometric rhythm. At 5.90 s everything cuts to black, holding the mark alone for a long beat (and in the one-colour variant, writing the brand name out letter-by-letter from the mark).

Two colour directions share this one recipe and exact 30-scene rhythm:
- **Bright (`bright`)**: 60 fps (422 frames), bright studio whites and warm creams punctuated by deep blacks, full-spectrum rainbow accents, ending on a pure black mark-only hold.
- **One colour (`one-colour`)**: 30 fps (211 frames), one vivid brand accent (`CONFIG.accent`, default `#0F52C7`) paired only with deep obsidian (`#0A0B10`) and crisp white (`#F7F9FB`), ending on a black hold where the name writes itself out from the mark. All dark/light tints, glows, sky stops, CRT phosphor shades and duotone overlays derive automatically from `CONFIG.accent`.

## Format

| Thing | Value |
|---|---|
| Frame | `1920x1080` (16:9) or `1080x1920` (9:16). All 10 templates adapt cleanly to both shapes using `unit = Math.min(width, height)`. |
| Frame rate & count | Bright: `60 fps`, `422 frames` (`7.033333 s`). One colour: `30 fps`, `211 frames` (`7.033333 s`). |
| Mark lock | Exact pixel center `(width/2, height/2)` (measured bounding-box center <= `1.0 px` off in every scene), constant even size `Math.round(unit * 0.118 / 2) * 2` (`128 px` on 1080p). |
| Export | H.264, `--bitrate 12`, stereo 48 kHz, integrated loudness about `-14 LUFS`, true peak <= `-1.0 dBTP`. |

## Mark contract (pixel-exact center)

Supply the brand mark as one clean monochrome SVG path inside `viewBox="0 0 100 100"` whose outer silhouette touches `[10, 90]` on both X and Y axes. That guarantees its mathematical bounding-box center is `(50.0, 50.0)`. Place it inside an even-pixel box (`left: width/2 - markSize/2, top: height/2 - markSize/2`) on the top `zIndex` of every scene so nothing ever shifts the mark by even one pixel.

## Type and colour

| Role | Font | Size (% of `min(W, H)`) | Colour |
|---|---|---|---|
| Lockups, UI chrome, lists, cropped marquees | Plus Jakarta Sans 500–800 | Lockups 5.6–7.2%, lists 6.4–6.8%, stacked clamp 25%, cropped marquee 34–42% | Bright: `#111111` / `#ffffff`. One colour: `#ffffff` / `#0a0b10` / dark shade of `CONFIG.accent`. |
| Terminal CRT, keyboard dock, ASCII matrix, token tiles | JetBrains Mono 400–700 | CRT 4.0%, tiles 6.2%, ASCII 1.7% | CRT phosphor tint derived from `CONFIG.accent`, tiles `#0a1220` / `#94a3b8` |
| Opening script greeting (Bright variant only, S03) | Caveat 600 italic | 12.5% | `#1c1c1e` |

Install required weights before rendering (`Caveat` is needed for the `bright` variant only):
```sh
plastic fonts install "Plus Jakarta Sans" --styles 400,500,600,700,800
plastic fonts install "JetBrains Mono" --styles 400,500,700
plastic fonts install "Caveat" --styles 400,600   # bright variant only
```

## Pictures: stock only

Real stock photos and stock video from Pexels via `plastic stock` only. Never use AI-generated images or video, and never show third-party logos, app icons, or real social network brands.
- **Bright stock**: clean unbranded studio phone back (S15), dark macro camera lens (S19), dark diagonal woven/brushed texture (S20), hands holding a plain colored card up to the camera (S24), and a moving top-down aerial green forest drone video (S26).
- **One-colour stock**: dark misty forest or night landscape photo with strong light/dark contrast graded to brand-accent duotone (S15), moving cumulus clouds video tinted with the brand accent (S24), and a dark night sky or landscape banner inside the dark phone profile (S25).
- **Photo framing**: every photo mode in `stock-stage.tsx` uses `object-fit: cover` with `CONFIG.focusX`, `CONFIG.focusY` (0..1, the point in the photo placed behind the mark; default `0.5, 0.5`) and `CONFIG.zoom` (default `1.0`). Never hardcode photo-specific pixel offsets in templates.
- Invent neutral network names for phone mockups (e.g., `WorkGrid`, `Threadboard`, `Pulse`). Keep every credit in `work/credits.txt`.

## Scene grammar (fractions of reel length D = 7.033 s)

Cut on exact 30 fps frame boundaries (`f30 / 30`, full JS float precision — exact for 60 fps too). Cuts start ultra-fast (`2f = 0.067 s`) and decelerate smoothly up to `16f = 0.533 s`, followed by a `34f = 1.133 s` blackout hold.

| # | From | To | Dur (s) | Bright ("bright") | One colour ("one-colour") | Template | Editing principles used |
|---|---|---|---|---|---|---|---|
| S01 | 0.000 | 0.009 | 0.067 | 6-band rainbow wave + rainbow mark | White UI strip + accent badge mark | `wave-hub.tsx` / `mark-lockup.tsx` | Land on the beat, Match the shape across the cut, Keep one beat |
| S02 | 0.009 | 0.019 | 0.067 | Architectural construction circles + grid | Dithered accent-to-white sky horizon | `radial-orbit.tsx` / `stock-stage.tsx` | Land on the beat, Match the shape across the cut, Lead the eye with one color |
| S03 | 0.019 | 0.028 | 0.067 | Cursive "hello" + rainbow mark | Rounded prompt input bar | `mark-lockup.tsx` | Land on the beat, Match the shape across the cut |
| S04 | 0.028 | 0.038 | 0.067 | `[mark] Cut` clean lockup | Segmented pill navigation bar | `mark-lockup.tsx` | Land on the beat, Match the shape across the cut |
| S05 | 0.038 | 0.047 | 0.067 | Concentric rainbow C-arcs rotating | Deep obsidian `[mark] name` | `radial-orbit.tsx` / `mark-lockup.tsx` | Land on the beat, Change the shape / keep the material |
| S06 | 0.047 | 0.057 | 0.067 | Accent precision dial ticks + accent mark | Dithered accent sky + dark shortcut dock | `radial-orbit.tsx` / `mark-lockup.tsx` | Land on the beat, Match the shape across the cut, Lead the eye with one color |
| S07 | 0.057 | 0.066 | 0.067 | Fine staggered dot grid drifting | Dark accent ASCII data matrix | `pattern-wall.tsx` | Land on the beat, Keep one beat |
| S08 | 0.066 | 0.076 | 0.067 | Multi-colour mini-mark wallpaper | Giant cropped dark-accent marquee | `pattern-wall.tsx` / `marquee-crop.tsx` | Land on the beat, Match the shape across the cut, Lead the eye with one color |
| S09 | 0.076 | 0.090 | 0.100 | `Edit [mark] Export` flanked lockup | Curved horizontal monochrome scanlines | `mark-lockup.tsx` / `wave-hub.tsx` | Land on the beat, Match the shape across the cut |
| S10 | 0.090 | 0.104 | 0.100 | Translucent accent sine ribbon | Brand accent `[mark] Cut` | `wave-hub.tsx` / `mark-lockup.tsx` | Land on the beat, Match the shape across the cut (pin & swap) |
| S11 | 0.104 | 0.118 | 0.100 | Giant stacked `Cut / [mark] / Cut` | Obsidian `[mark] Grade` | `mark-lockup.tsx` | Land on the beat, Match the shape across the cut (pin & swap) |
| S12 | 0.118 | 0.137 | 0.133 | 8-petal translucent rainbow rosette | Crisp white `[mark] Review` | `radial-orbit.tsx` / `mark-lockup.tsx` | Land on the beat, Match the shape across the cut (pin & swap) |
| S13 | 0.137 | 0.156 | 0.133 | Mac keyboard shortcut row (mark = key) | Brand accent `[mark] Export` | `mark-lockup.tsx` | Land on the beat, Match the shape across the cut (pin & swap) |
| S14 | 0.156 | 0.175 | 0.133 | Twisting wireframe squircle web | Vivid electric accent ASCII waterfall | `radial-orbit.tsx` / `pattern-wall.tsx` | Land on the beat, Change the shape / keep the material |
| S15 | 0.175 | 0.199 | 0.167 | Stock studio phone back + silver mark | Stock dark forest/night landscape in brand-accent duotone | `stock-stage.tsx` | Push in for scale, Match the shape across the cut, Lead the eye with one color |
| S16 | 0.199 | 0.223 | 0.167 | Vertical rolling feature list | Brand accent vertical rolling feature list | `rolling-list.tsx` | Match the shape across the cut, Speed ramps (ease-out) |
| S17 | 0.223 | 0.246 | 0.167 | Matte charcoal `[mark] STUDIO` | Ring of 8 orbiting geometric accent shapes | `mark-lockup.tsx` / `radial-orbit.tsx` | Land on the beat, Change the shape / keep the material |
| S18 | 0.246 | 0.275 | 0.200 | 3 glowing concentric progress rings | Curved CRT terminal behind scanlines | `radial-orbit.tsx` / `terminal-crt.tsx` | Land on the beat, Change the shape / keep the material |
| S19 | 0.275 | 0.308 | 0.233 | Stock black camera lens iris rotating | Dark UI notification stack (active row = mark) | `stock-stage.tsx` / `rolling-list.tsx` | Push in for scale, Match the shape across the cut |
| S20 | 0.308 | 0.341 | 0.233 | Stock dark texture + accent badge | Brand accent `[mark] name` | `stock-stage.tsx` / `mark-lockup.tsx` | Land on the beat, Lead the eye with one color |
| S21 | 0.341 | 0.379 | 0.267 | Vivid gradient `[mark] Audio` | Light phone profile #1 (`WorkGrid`, mark = avatar) | `mark-lockup.tsx` / `phone-profile.tsx` | Show the UI, Match the shape across the cut |
| S22 | 0.379 | 0.422 | 0.300 | Deep wine pulsing waveform | Dark phone community #2 (`Threadboard`, on brand accent) | `wave-hub.tsx` / `phone-profile.tsx` | Land on the beat, Match the shape across the cut |
| S23 | 0.422 | 0.464 | 0.300 | Giant light-silver cropped marquee | Dithered accent-white sky horizon (callback S02) | `marquee-crop.tsx` / `stock-stage.tsx` | Speed ramps, Frame the offer / callback |
| S24 | 0.464 | 0.517 | 0.367 | Stock hands holding plain colored card | Stock moving clouds tinted vivid brand accent | `stock-stage.tsx` | Push in for scale, Lead the eye with one color |
| S25 | 0.517 | 0.569 | 0.367 | 24 concentric chartreuse contour squares | Dark phone social #3 (`Pulse`, stock night banner) | `radial-orbit.tsx` / `phone-profile.tsx` | Match the shape across the cut, Change the shape / keep the material |
| S26 | 0.569 | 0.630 | 0.433 | Stock aerial forest video pulling back | Dark dot-grid tagline card | `stock-stage.tsx` / `mark-lockup.tsx` | Pull back for scale, Slow down to let words read |
| S27 | 0.630 | 0.692 | 0.433 | 6 thick colourful curved radiating splines (`2.5%` unit width) | Giant cropped marquee (callback S08) | `wave-hub.tsx` / `marquee-crop.tsx` | Change the shape / keep the material, Frame the offer / callback |
| S28 | 0.692 | 0.763 | 0.500 | Tall vertical rolling feature list | Two-phase broken-letter tile wall (uneven widths) | `rolling-list.tsx` / `pattern-wall.tsx` | Speed ramps, Keep one beat |
| S29 | 0.763 | 0.839 | 0.533 | 6 thick rainbow ribbons (`2.5%` unit width) zipping into mark (`MotionBlur`) | Brand accent vertical rolling list slowing down (callback S16) | `wave-hub.tsx` / `rolling-list.tsx` | Carry motion across the cut, Drop the sound before the reveal, Callback |
| S30 | 0.839 | 1.000 | 1.133 | Pure black, white mark held still | Deep obsidian hold (0.27 s) then name writes out from mark | `black-reveal.tsx` | Land on the beat, Build the logo from the mark, Hold the big word for a beat |

## Motion rules

- **Mark immobility**: Never apply camera shake, scale jitter, or translate drift to the mark container during S01–S29 (and S30's initial hold). Everything around the mark moves; the mark itself stays within `<= 1.0 px` of `(width/2, height/2)`.
- **No static frames**: Even in 0.067 s–0.100 s scenes, the surrounding world has smooth cubic `ease-out` (`1 - (1 - u)^3`) motion — rotating arcs, drifting grids, scrolling lists, subtle 2–8% camera pushes/pulls on stock, pulsing waveforms. Only S30's final hold is deliberately still.
- **Convergence with real blur**: In Bright S29 (`converging-ribbons`), the 6 ribbons zip inward over the final `0.31 s` (`retractAt: 0.22`, `u^2.1`; `wave-hub.tsx` defaults `retractAt` to `0.35`, so override `retractAt: 0.22` for Bright S29) wrapped in `MotionBlur` (`samples={14}`, `fps={60}`), vanishing cleanly on the cut to S30.
- **Name write-out**: In One-Colour S30 (`black-reveal.tsx`, `mode: 'write-out'`), hold the mark dead-center for `0.267 s` (8 frames at 30 fps) so the drop lands hard, then glide the mark left with cubic `ease-out` over `0.30 s` while revealing the brand name letter-by-letter, holding the finished lockup for the final `0.567 s`.
- **Hard cuts only**: Zero crossfades. Every transition is a frame-exact hard cut locked to the percussive pulse.

## Sound map

- **Pulse on every cut (S01–S29)**: One dry percussive hit/click on every cut start (`f30 / 30`), panning gently left/right for kinetic width. Keep each hit shorter than `70%` of its scene gap so crisp micro-silences open up between the slower late cuts (S24–S29).
- **Sub-punch build**: Layer a tight low kick underneath hits from S11/S15 onward so the decelerating rhythm gains weight.
- **Silence drop before reveal**: End the S29 hit cleanly by `5.74 s`, leaving a `~0.16 s` near-silent tension breath (or soft rising shimmer in Bright) right before `5.90 s`.
- **Reveal drop (S30, 5.900 s)**: One deep resonant sub-drop + warm chord chime right on frame 177 (`5.900 s`), decaying naturally to silence by `7.033 s`. In One-Colour mode, add crisp quiet key ticks synced to each revealed letter during `6.17–6.47 s`.
- **Master**: Target `-14 LUFS`, true peak <= `-1.0 dBTP`.

## Templates

Copy any needed template into `work/`, edit only the `CONFIG` block at the top, and place with `plastic graphic` or generate a `timeline.tsx` and apply it with `plastic source apply <project> timeline.tsx` (pass `--eval` if `timeline.tsx` uses loops or helper functions). Every template works at both `1920x1080` and `1080x1920`, keeps the mark locked at exact `(width/2, height/2)`, derives all accent shades/glows/gradients from `CONFIG.accent`, and draws a clean stand-in when stock assets are omitted.

Test every edit with `plastic code check <file> --width <W> --height <H> --duration <D> --sheet <png>` (omit `--frames`, because `plastic code check` requires at least 6 frames, or pass `--at` for exact timestamps). When inspecting rendered project frames with `plastic look --at`, always pass mid-frame times `(frame + 0.5) / fps` (for example `(4 + 0.5) / 30 = 0.15`) so frame-boundary rounding never lands on the preceding scene.

| Template | Modes | Key `CONFIG` fields to set | Assets |
|---|---|---|---|
| `mark-lockup.tsx` | `word-right`, `word-flank`, `stacked-clamp`, `script-left`, `prompt-bar`, `nav-pills`, `ui-strip`, `keyboard-row`, `keyboard-dock`, `tagline-card` | `mode`, `accent`, `bg`, `bg2`, `ink`, `muted`, `markFill`, `markBadge`, `markPath`, `text`, `textLeft`, `textRight`, `subLines`, `pills`, `sideList`, `keysLeft`, `keysRight`, `dockKeys`, `duration` | none |
| `radial-orbit.tsx` | `arch-grid`, `rainbow-arcs`, `dial-ticks`, `rainbow-rosette`, `wire-spiral`, `progress-rings`, `concentric-contours`, `badge-ring` | `mode`, `accent`, `bg`, `markFill`, `markPath`, `ringColors`, `rosetteColors`, `rainbowColors`, `contourColor`, `duration` | none |
| `wave-hub.tsx` | `rainbow-wave`, `sine-ribbon`, `audio-waveform`, `curved-scanlines`, `radiating-splines`, `converging-ribbons` (with `MotionBlur`) | `mode`, `accent`, `bg`, `markFill`, `markPath`, `waveColor`, `barColor`, `rainbowColors`, `retractAt`, `duration` | none |
| `rolling-list.tsx` | `plain-list`, `notification-stack` | `mode`, `accent`, `bg` (optional), `ink`, `muted`, `markFill`, `markPath`, `itemsAbove`, `itemsBelow`, `notifications`, `duration` | none |
| `marquee-crop.tsx` | giant top/bottom edge-cropped opposite-scroll marquee (with optional horizontal rules) | `accent`, `bg` (optional), `textColor` (optional), `word`, `markFill`, `markPath`, `rules`, `duration` | none |
| `pattern-wall.tsx` | `dot-grid`, `mark-wallpaper`, `ascii-matrix`, `token-tiles` (two-phase light-to-dark flip) | `mode`, `accent`, `bg` (optional), `secondary`, `darkBg`, `dotColor`, `markFill`, `markBadge`, `markPath`, `tokens`, `matrixChars`, `wallpaperColors`, `vivid`, `flipAt`, `duration` | none |
| `stock-stage.tsx` | `device-back`, `lens-iris`, `textured-badge`, `hands-device`, `aerial-framed`, `duotone-landscape`, `dither-sky`, `clouds-blue` / `clouds-accent` | `mode`, `accent`, `bg` (optional), `badgeColor`, `tintColor`, `markFill`, `markPath`, `focusX`, `focusY`, `zoom`, `duration` | `media` (stock photo or video) |
| `terminal-crt.tsx` | curved retro CRT terminal behind horizontal scanlines typing glowing monospace lines | `accent`, `bg` (optional), `textColor` (optional), `okColor` (optional), `markFill`, `markPath`, `lines`, `duration` | none |
| `phone-profile.tsx` | `workgrid` (light), `threadboard` (dark community on accent), `pulse` (dark social with banner) | `variant`, `accent`, `bg`, `brandName`, `handle`, `domain`, `networkName`, `bannerTitle`, `headline`, `bio`, `postTitle`, `postBody`, `ctaLabel`, `joinLabel`, `aboutHeading`, `followingCount`, `followersCount`, `markFill`, `markPath`, `duration` | `banner` (optional, for `pulse`) |
| `black-reveal.tsx` | `hold` (pure black mark hold), `write-out` (center hold then glide left + letter-by-letter name write-out) | `mode`, `bg`, `markFill`, `textColor`, `markPath`, `name`, `holdDuration`, `writeDuration`, `duration` | none |

## Common failures checklist

- **Drifting mark center**: Mark off by > 1 px in phone mockups, list rows, or lockups because flex centering shifted when companion text changed width, or because a `border` on a `content-box` avatar circle shifted the mark by `+borderWidth` px. Always position the mark absolutely at `(width/2 - markSize/2, height/2 - markSize/2)` with `boxSizing: 'border-box'` on any bordered container, use symmetric `drop-shadow(0 0 ...)` halos (no vertical offset), and anchor surrounding elements relative to `(cx, cy)`.
- **Third-party logos or social brands**: Leaving real social network names or device brand logos on stock photos or phone mockups. Always pick unbranded stock and invented neutral network names.
- **AI-generated or frozen stock**: Use Pexels stock video for aerial and cloud shots, and give every still stock shot continuous slow push/pull/rotation.
- **8-bit gradient banding**: Dithered sky gradients band in H.264 without fine grain; `stock-stage.tsx` (`dither-sky`, `duotone-landscape`, `clouds-blue`/`clouds-accent`) and `mark-lockup.tsx` (`keyboard-dock`) include a fast CSS micro-dither grain layer (`opacity: 0.14–0.28`).
- **Frame rounding gaps or wrong `plastic look` frames**: Rounding `start`/`end` to 3 decimals creates 1-frame overlaps or black flashes at 60 fps—always use exact `f30 / 30` full-precision floats. When checking frames with `plastic look --at`, pass mid-frame times `(frame + 0.5) / fps` so timestamps never floor down to the previous scene.
- **Unleveled audio or missing silence breath**: Running continuous loud music over the 5.90 s cut kills the drop. Drop the energy right before 5.90 s and normalize the final mix to `-14 LUFS`.

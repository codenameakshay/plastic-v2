# Story launch film: house style

A 16:9 (adapts to 9:16) narrated four-act product launch film (60–75 s, 60 fps): "everything we make evolves", then the one category that never got easier, a dead-silent pivot into a bright product world, and a 3D grey museum callback ending on a clean white end card. Built from real Pexels stock photography, real product screenshots, Three.js 3D architecture, crisp code graphics, and calm documentary narration.

Follow the core motion, cut, and sound rules in `plastic docs editing-principles` and lock the five lines in `work/glue.md` before the first cut.

## Format

| Thing | Value |
|---|---|
| Frame | 1920x1080 (16:9), 60 fps. All templates adapt cleanly to 1080x1920 (9:16). |
| Length | 60–75 s (75.0 s / 4,500 frames in the reference cut). Roughly 150–170 words at 2.1–2.4 words/sec plus dramatic pauses. |
| Export | H.264, `plastic export <project> <out> --fps 60 --bitrate 12 --target-lufs -14 --limiter-ceiling-dbtp -1`, stereo 48 kHz, -14 LUFS (±0.5), true peak `<= -1.0 dBTP`. |

## Pictures: stock, real UI & neutral mark only

- **Real Pexels stock photography** for Act 1 (`earth`, 3–4 shots per evolution category: Light, Maps, Money, Music, Computers) and the Act 2 archival B&W office shot (`plastic stock "<concrete subject>" --aspect wide --limit 8 --sheet <png>`). Never use AI-generated images or video.
- **No third-party brand logos, app icons, or real competitor UI.** Invent generic legacy tool chrome and neutral SVG glyphs for Act 2; inspect every stock photo contact sheet to reject brand logos.
- **One flat-colour product mark via `CONFIG.logoPath`.** Pass a single `100x100` SVG path (`fill-rule="evenodd"`) in `act3-until-now-logo.tsx` and `act4-museum-endcard.tsx`. Never copy a reference brand mark. The default neutral mark is a rounded frame with a vertical bar and play cutout built directly from the letters of `"Until now."` (the `o` grows and squares off into the frame, the `l` stem becomes the bar, and the `.` full stop stretches into the play shape).
- **Real screenshots of the product being launched** (`screens` input) for Act 3 (window reveal, blooming glow-ring cards, and the click-to-result demo).
- **3D grey museum room** in Act 4 built with Three.js (`@react-three/fiber`) holding physical 3D callback artifacts on white plinths, or real gallery stock with cutouts.
- Keep every stock credit line in `work/credits.txt`.

## Type and colour

| Role | Font | Weight & Size (share of 1080p height) | Colour |
|---|---|---|---|
| Thesis lines (Act 1) | Plus Jakarta Sans | 500, ~5.6% (60 px) | `#f5f5f7` on `#000001` |
| Locked category words (Act 1) | Plus Jakarta Sans | 700, ~20.0% (216 px, auto-scales for long words), tracking `-0.035em` | `#ffffff` with subtle soft drop shadow |
| Documentary subtitles (Acts 2 & 4) | Inter | 500, ~3.5% (38 px), centred at `bottom: 5.2%` | `CONFIG.color` (default `#f9ec06`) with tight dark shadow |
| Macro filmed-screen text (Act 2) | Inter / JetBrains Mono | 500–800, 4.8%–5.6% (52–60 px), 5–7 lines fill frame & bleed off edges | `#18181b` on `#d4d2d6` with `#f2df4b` highlight |
| Pivot line (`Until now.`) | Plus Jakarta Sans | 600, ~10.0% (108 px), tracking `-0.03em` | `#f5f5f7` on `#030306` |
| Brand wordmark & glow-ring tagline (Act 3) | Plus Jakarta Sans | 600–800, 5.0%–12.8% (54–138 px, auto-scales for long brand names) | `CONFIG.logoColorDark` (default `#141416`) on `#fbf9fc` |
| End card CTA, wordmark & bottom line | Plus Jakarta Sans / Inter | 500–700, 3.5%–4.1% (38–44 px); bottom line 2.2% (24 px) | `#3f3f46` / `CONFIG.accent` / `#52525b` on `#fbf9fc` |

Install fonts before rendering so Chromium never falls back:
`plastic fonts install "Plus Jakarta Sans" --styles 400,500,600,700,800`,
`plastic fonts install "Inter" --styles 400,500,600,700`,
`plastic fonts install "JetBrains Mono" --styles 400,500,700`.

**Colour narrative:** Acts 1–2 live in void black `#000001`, invented legacy desktop props (bruised purple `#5e0274`, harsh flat sky blue `#318fdd`, and clinical monitor grey `#d4d2d6` with highlighter `#f2df4b`), and documentary subtitles (`CONFIG.color`, default `#f9ec06`). Act 3 breaks into the brand's bright accent (`CONFIG.accent`, default warm apricot `#fdb064`), clean white `#fbf9fc`, and a soft breathing glow ring (`CONFIG.ringColors`, or set to `null` to auto-derive a harmonious ring from `CONFIG.accent`). Act 4 cools into gallery concrete grey `#8f9095` / `#626368`, then snaps back to crisp white `#fbf9fc` with the mark and wordmark in `CONFIG.accent` (default `#141416`).

## Scene grammar (fractions of total film length D)

`structure.json` holds these exact spans and events. Cut every shot on a 60 fps frame boundary and lock word reveals, highlighter sweeps, and card blooms to ElevenLabs word onsets.

| # | Scene | Act | From | To | What | Template | Editing principles used |
|---|---|---|---|---|---|---|---|
| 1 | Opening | 1 | 0.0000 | 0.0600 | Earth on pure black with slow push-in, luminous ribbon wipe, small centered thesis lines revealing word by word | `act1-opening.tsx` | Push in for scale, Hold the big word for a beat, Audio leads the cut |
| 2 | Evolution montage | 1 | 0.0600 | 0.2027 | Hard fast cuts (0.45–0.50 s) under huge locked centered category words (`Light`, `Maps`, `Money`, `Music`, `Computers`), 0.50 s black beat, fast `MotionBlur` dock zoom (`and this?`) | `act1-montage.tsx` | Cut long tasks, Land on the beat, Match the shape across the cut, Keep one beat |
| 3 | History collage | 2 | 0.2027 | 0.2373 | Centered white line on black while 6 vintage invented UI windows pop around the margins with `back-out` | `act2-history-collage.tsx` | Cut long tasks, Land on the beat, Keep one beat |
| 4 | Macro screen bloat | 2 | 0.2373 | 0.3293 | Tight macro filmed monitor (5–7 huge rows fill the frame and bleed off both sides, curved-screen barrel bend, RGB + wave moiré, shallow DOF vignette) cycling 3 bloated legacy panels with one readable hero line centered per spoken phrase | `act2-macro-screen.tsx` | Cut long tasks, Push in on key words, Slow down to let words read |
| 5 | Badge & gravity rain | 2 | 0.3293 | 0.3793 | Legacy icon on black with red badge ticking (`8 -> 36 -> 52 -> 99+`), hard cut to sky blue `#318fdd` as 50 tool buttons rain under gravity (`MotionBlur`) and pile up | `act2-rain-pile.tsx` | Land on the beat, Lead the eye with one color, Keep one beat |
| 6 | Archive & notifications | 2 | 0.3793 | 0.4687 | Archival B&W 4:3 office photo on black with decisive documentary push-in landing squarely on the final word before cutting tightly at 3.00 s to purple desktop `#5e0274` with 5 alerts sliding in rapidly from top-right (`MotionBlur`) | `act2-archive-notifs.tsx` | Land on the beat, Push in on key words, Lead the eye with one color |
| 7 | Macro brief & highlighter | 2 | 0.4687 | 0.5433 | Tight macro curved screen (6 large lines bleeding off edges) with 3 sequential highlighter sweeps (`multiply` blend) centered on each spoken phrase, panning down into a giant idle blinking cursor box | `act2-macro-screen.tsx` | Follow the cursor / pan, Slow down to let words read, Lead the eye with one color |
| 8 | Silence & logo pivot | 3 | 0.5433 | 0.6720 | 0.95 s pure silence on black -> `Until now.` holds -> the `o` grows & squares into the rounded frame, the `l` stem glides in as the bar cutout, and `.` stretches into the play cutout (`MotionBlur`), locking into flat `CONFIG.logoPath` -> accent bloom opens bright desktop & macOS window -> workspace chrome lands on key word, bold wordmark lands on product name, cross-zooms to real UI | `act3-until-now-logo.tsx` | Build the logo from the words, Drop the sound before the reveal, Move the sound with the object, Hold the big word for a beat |
| 9 | Bright world & click demo | 3 | 0.6720 | 0.8773 | Full-width agent task list (>=75% frame width) pushing in and tracking each row as it ticks to Ready -> 3 real product cards blooming inside an unclipped breathing glow ring (`ringColors` or derived from `accent`) -> vertical match-cut tagline -> cursor glides & clicks -> instant result | `act3-tasks-glow-ring.tsx` | Show the click then result, Follow the cursor, Match the shape across the cut, Lead the eye with one color |
| 10 | Museum callback & end card | 4 | 0.8773 | 1.0000 | Three.js 3D grey museum room with skylights & white plinths holding Act 1 evolution objects, gliding to hero pedestal where old icon morphs to flat `CONFIG.logoPath` -> exact position-locked match cut to pure white end card with 4 rhythmic beat pulses in `CONFIG.accent`, left CTA, right wordmark, and readable 24 px bottom line | `act4-museum-endcard.tsx` | Land on the beat, Match the shape across the cut, Move the sound with the object, Frame the offer with the first shot, Hold the big word for a beat |

Top track for the full film: either `subtitles-overlay.tsx` (single drop-in graphic) or **native GPU `<text>` items** (`fontFamily="Inter"`, `fontWeight={500}`, `fontSize={38}`, `color="#f9ec06"`, `transform={{ y: 465 }}`, `shadowColor="#000000"`, `shadowBlur={12}`) during Acts 2 and 4. Prefer native GPU `<text>` items for 60 fps exports: keeping only one `<code>` item active per frame avoids Chrome bundle-switching overhead and speeds up `look` and `export` by 5–10x.

## Motion rules (with numbers)

- **Easing**: Never linear on entrances or camera moves. Use `expoOut` (`1 - 2^(-10t)`) for dock zoom, notification slides, word-to-mark morph, and wordmark reveal; `backOut` (`c1 = 1.4–1.5`) for popping cards, ready ticks, and opening windows; cubic `easeInOut` for camera dollies, task-row tracking, archival push-in, pans, and bloom transitions.
- **No dead holds**: Every shot moves cleanly toward a beat or spoken word. In the B&W archive shot, land a decisive `1.05 -> 1.48` push-in right on the closing word; in the opening Act 3 window, bring workspace chrome in on the first key word and lock the wordmark on the product name. Only deliberate pauses (black beat `0.50 s`, silence beat `0.95 s`, `Until now.` hold `0.60 s`, final end card settle `1.5 s`) stay still.
- **Real `MotionBlur`**: Wrap fast motion windows only (`fps={60}`, `samples={10..16}`): the `0.42 s` dock zoom, the `1.55 s` gravity icon drop, the `0.28 s` notification slide-ins, and the `1.30 s` word-to-mark assembly. Return sharp renders outside those windows so 1080p60 exports stay fast and crisp.
- **Match-cut anchors**: Keep category words dead center (`50%, 50%`) across rapid montage cuts; keep the `o` of `Until now.` locked at `50%, 50%` as it squares into the flat mark; keep the flat mark locked at the exact pixel center and size across the 3D museum -> white end card cut.

## Sound map

- **Voice**: One calm, deep documentary narrator via `plastic voice <project> "<phrase>" --engine elevenlabs --voice <id> --speed 1.02 --stability 0.52 --style 0.18`, one call per phrase. Transcribe/read cached ElevenLabs word timings (`plastic audio transcribe <project> <media> --format json`) before locking cuts and reveals.
- **Acts 1–2 Music (`0.0000 -> 0.5433 D`)**: Dark minimal ambient pulse (~146 BPM, quarter note `0.41 s`), ducked `-9 dB` under speech (`plastic audio duck <project> --music <id> --amount -9 --threshold -34 --attack 0.12 --release 0.35`).
- **Silence Drop (`0.5433 -> 0.6067 D`)**: Hard music cut before `Until now.` (drop the sound before the reveal). Only the voice and a rising harmonic shimmer bridge (`sfx_logo_riser`) as the flat mark assembles from the words.
- **Acts 3–4 Music (`0.6067 -> 0.9580 D`)**: Warm uplifting major-9th ambient score, ducked `-9 dB` under speech, fading cleanly at the museum -> end card match cut.
- **SFX**: `whoosh` on dock zoom and accent bloom; `hit` on gravity sky cut and hero plinth morph; subtle `pop` on notification slides; crisp `ding` as tasks tick to Ready; tactile `click` on the product demo action; 4 crystalline chimes spaced `0.41 s` apart on the end card synced to the beat pulses.
- **Loudness & headroom**: Compress spiky voice tracks with `plastic audio compress <project> <media> --replace` if needed, measure with `plastic audio loudness <project>`, and master directly at export with `plastic export <project> <out> --fps 60 --bitrate 12 --target-lufs -14 --limiter-ceiling-dbtp -1` (-14 LUFS ±0.5, true peak `<= -1.0 dBTP`).

## Templates & CONFIG keys to set

Copy each template into `work/scenes/`, edit only the `CONFIG` block at the top, bind your stock/screenshot media IDs, and check with `plastic code check <file> --width 1920 --height 1080 --fps 60 --duration <D> --sheet <png>` (omit `--frames`, which must be at least 6, or pass `--at`; also check `--width 1080 --height 1920` for vertical). When inspecting rendered frames with `plastic look --at`, always pass mid-frame times `(frame + 0.5) / 60` so timestamps never floor down to the previous frame.

| Template | Role | Required `CONFIG` keys | Assets |
|---|---|---|---|
| `act1-opening.tsx` | Earth on black, ribbon wipe, word-by-word thesis lines | `lines`, `planetEnd`, `ribbonStart`, `ribbonEnd` | `planet` |
| `act1-montage.tsx` | Locked huge category words over hard-cut stock + black beat + dock zoom | `categories`, `blackBeatStart`, `dockStart`, `dockBadge`, `legacyAppAccent` | `light1..4`, `map1..3`, `money1..3`, `music1..3`, `comp1..4` |
| `act2-history-collage.tsx` | Centered thesis line + 6 vintage invented UI windows popping in margins | `words`, `cards`, `cardButtons` | none |
| `act2-macro-screen.tsx` | Tight curved filmed-monitor macro (`mode: 'bloat'` or `'brief'`) | `mode`, `bloatPanels`, `bloatCodecRows`, `bloatTrackLabels`, `bloatHeroClip`, `bloatMenuRows`, `briefHeader`, `briefMeta`, `briefLines`, `emptyBoxHeader`, `emptyBoxTools`, `emptyBoxButton`, `highlighter` | none |
| `act2-rain-pile.tsx` | Ticking red badge icon on black -> sky blue gravity icon pile-up (`MotionBlur`) | `skyHeadline`, `badgeTicks`, `skyCutAt`, `legacyAppAccent` | none |
| `act2-archive-notifs.tsx` | Archival B&W 4:3 push-in landing on word -> deep purple desktop with stacking alerts (`MotionBlur`) | `pushMoveStart`, `pushMoveEnd`, `notifsCutAt`, `statusBarItems`, `statusBarTime`, `notifTimeLabel`, `notifications` | `archive` |
| `act3-until-now-logo.tsx` | Silence -> `Until now.` -> words build flat `CONFIG.logoPath` -> bright accent world, workspace chrome, wordmark & real UI | `brandName`, `tagline`, `pivotWord1`, `pivotWord2`, `sidebarItems`, `workspacePrompt`, `promptButton`, `logoPath`, `logoColorLight`, `logoColorDark`, `accent` | `appScreen` |
| `act3-tasks-glow-ring.tsx` | Full-width tracked task list -> unclipped breathing glow ring + 3 UI cards -> match-cut tagline -> cursor click & result | `brandName`, `workspaceMeta`, `feedHeading`, `readyCountSuffix`, `workingPill`, `applyButtonIdle`, `applyButtonDone`, `accent`, `ringColors` (`null` derives from `accent`), `buttonBg`, `statusActiveColor`, `statusPendingColor`, `tasks`, `cards`, `readyLine`, `lockedLine` | `screen1..4` |
| `act4-museum-endcard.tsx` | Three.js 3D grey museum room with callback plinths -> morph to flat `CONFIG.logoPath` -> match-cut clean white end card | `ctaLeft`, `ctaRight`, `footnote`, `logoPath`, `accent`, `morphAt`, `endCardAt`, `shimmerBeats` | none |
| `subtitles-overlay.tsx` | Documentary subtitles during Acts 2 & 4 | `color`, `cues` | none |

## Checklist of common failures

- **Copying a reference brand mark** instead of using a single flat-colour `CONFIG.logoPath` built cleanly from the words.
- **Glow ring blur clipped in a straight line (resting or expanding, 16:9 or 9:16).** Render the ring on full-frame `inset: 0` layers with smooth Gaussian `radial-gradient` alpha masks over `conic-gradient` (never an oversized `filter: blur()` box), and keep resting radius `<= 32%` of `min(width, height)` so the halo fades completely to `#fbf9fc` on all four sides and never clips when expanding off-screen.
- **Misaligned morphing letters before `"Until now."` changes.** Render real single-element typography until the exact first frame of the morph (`isolateAt`), then swap to vector shapes measured directly from the real glyphs' pixel ink bounds (masking out only those glyphs on the text) so nothing jumps across the swap frame.
- **Macro filmed screens framed too wide.** Push in 2–2.5x so 5–7 large lines fill the frame height, bleed off both sides, bend subtly like a curved monitor, and hold one clear readable phrase dead center per spoken line.
- **Task list crammed into a small column.** Give the four rows at least 70% of the frame width and track each tick vertically row to row.
- **Multi-second static holds.** Give every 2–3 s shot (such as the B&W archive photo and the opening Act 3 window) a clear move that lands on a spoken word.
- **Unreadable tiny footer text on the end card.** Keep the bottom line `>= 24 px` in high-contrast `#52525b`, or omit it cleanly (`footnote: ''`).
- **Frame-boundary flooring on `plastic look`.** Always pass mid-frame times `(frame + 0.5) / 60` to `plastic look --at`.
- **Third-party logos sneaking into stock photos** (especially headphones ear cups and retro computer badges — inspect every Pexels contact sheet and full-res candidate).
- **Skipping the silence drop before `Until now.`** If the dark pulse bleeds through the pivot, the Act 3 bright-world reveal loses half its punch.
- **Late word reveals or highlighter sweeps.** Always read ElevenLabs word timings and snap `at` and `hl` times to the real onsets.
- **Mark jump at the museum -> end card cut.** Match the hero pedestal mark's screen center and pixel size on the last 3D frame so the white end card locks pixel-for-pixel.

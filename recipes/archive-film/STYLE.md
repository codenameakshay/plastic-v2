# Archive launch film: house style

A 16:9 (adapts to 9:16) narrated found-documentary launch film (60–70 s, 24 fps): a calm, serious narrator traces a craft's history across aged archival footage from many eras where every picture matches what is spoken, hits a bottleneck on a dark visible antique map with a white route and crimson film splice mark, shrinks into a white-framed square that opens onto a full-frame turn, pivots after a sharp silence drop into a connected neon wireframe machine with a travelling dotted beam, and ends quietly over the curved Earth horizon and the flat white product mark.

Follow the core motion, cut, and sound rules in `plastic docs editing-principles` and lock your five glue lines in `work/glue.md` before the first cut.

## Format

| Thing | Value |
|---|---|
| Frame | 1920x1080 (16:9), 24 fps. Every template adapts cleanly to 1080x1920 (9:16). |
| Length | 60–70 s (67.0 s / 1,608 frames in the reference build). Roughly 125–145 calm documentary words plus dramatic pauses and a 5–6 s quiet ending. |
| Export | H.264, `plastic export <project> final.mp4 --size 1920x1080 --fps 24 --bitrate 12 --target-lufs -14 --limiter-ceiling-dbtp -1`, stereo 48 kHz, -14 LUFS (±0.5), true peak `<= -1.0 dBTP`. |

## Pictures: aged stock only, matched to every phrase

- **Real Pexels stock video and photos only** (`plastic stock "<concrete subject>" --video --aspect wide --limit 8 --sheet <png>`). Never use AI-generated images or video. Never repeat a clip anywhere in the film.
- **Every picture must show what is said — and maps must match their city.** Check every phrase of the script against its shot: splicing hands under hand-splicing, spinning film reels under the 1924 upright editing machine, magnetic tape reels under 1956, vintage CRT screens under digital timelines, clicking hands/consoles under a hundred clicks, a person speaking under voice, a camera lens under cameras, a screen wall under screens, and human hands on dials and keys under manual control. For the map scene (`route-map.tsx`), bind a vintage map (or per-city crops/photos via `mapAsset`, `mapPosX`, `mapPosY`, `mapScale`, `mapTone` in `CONFIG.stops`) centered on each city's actual region — **no place name on screen may contradict the city**. If no stock map fits, render coastlines from public-domain Natural Earth data in the same dark worn style with the route between the real positions.
- **Every era gets its own ageing and real contrast** so footage feels found rather than flat gray: crisp high-contrast 16 mm paper printout (`printout-16mm`), silver-gelatin B&W 16 mm grain + gate weave (`bw-16mm`), warm sepia film stock (`sepia-16mm`), 1980s warm-magenta VHS with scanlines (`vhs-80s`), deep cobalt phosphor CRT (`blueprint-crt`), deep muted oceanic cyan (`cyan-archive`), crimson optics (`optics-red`), B&W engineering patent plate (`patent-diagram`), and phosphor night-vision green (`night-vision`).
- **No impersonation, no logos, no invented URLs.** Never show a real person as a named historical figure, and note in `work/credits.txt` that archival looks are staged from stock media. Inspect every stock candidate at full size for logos or software names.
- **Any brand**: Pass one flat geometric `100x100` SVG path (`fill-rule="evenodd"`) in `CONFIG.markPath`, the product name in `CONFIG.brandName` (auto-sized for 3–14+ letters), and the brand accent in `CONFIG.accent` (default `#5BE0D4`; wireframe glow, grid tint, atmospheric rim, and complementary beam shades derive automatically from `CONFIG.accent` and `CONFIG.beamColor`).

## Type and colour

| Role | Font | Weight & Size (share of frame) | Colour |
|---|---|---|---|
| Centered lit-word narration | Inter | **700 Bold**, **4.2%** of 1080p height (45 px; 3.9% / 42 px inside white square; 5.2–6.2% of width on 9:16), tracking `-0.025em` | `#FFFFFF` (newest 2–3 words at `100%`, earlier words clearly readable at `72%`) over a soft borderless dark radial scrim on light footage |
| Antique map location titles | Plus Jakarta Sans | 700, 5.2% of 1080p height (56 px, auto-scales above 10 chars), uppercase, tracking `0.30em` | `#FFFFFF` with subtle phosphor glow |
| Printout, CRT & wireframe labels | JetBrains Mono | 600–700, **>= 2.0%** of frame height (22–24 px minimum on 1080p, 35 px on 9:16) | `#191815` on bright `#D5D2C7` paper, `#E6F2FF` on `#112EB8` CRT, derived bright core on `#010101` |
| Closing brand wordmark | Plus Jakarta Sans | 800, 9.6% of height (auto-scales cleanly for 3–14+ letters), tracking `0.08em` | `#FFFFFF` paired with flat white `CONFIG.markPath` |

Install fonts before rendering:
`plastic fonts install "Inter" --styles 400,500,600,700`,
`plastic fonts install "Plus Jakarta Sans" --styles 400,500,600,700,800`,
`plastic fonts install "JetBrains Mono" --styles 400,500,600,700`.

**Colour narrative:** Opens on warm paper white `#FDFDFA`, snaps into luminous high-contrast 16 mm printout `#D5D2C7` with dark ink `#191815`, moves through rich silver B&W, warm sepia 16 mm, 1980s magenta VHS, cobalt CRT `#112EB8`, and moody cyan CRT; drops into a dark obsidian engraved antique map `#06080A` with visible coastlines, place names, paper folds, white route `#F7F9FB`, and bold crimson film splice mark `#D80B24`; shocks to `#FDFDFA` pure paper white framing a cyan square before growing into a deep-indigo full-frame speaker; surges through crimson optics, blue screens, patent plate, B&W sprockets, and phosphor night-vision green `#1EE83B`; pivots after silence into pure `#010101` black with mint-cyan `CONFIG.accent` (`#5BE0D4`) wireframes and a travelling orange-red dotted beam `CONFIG.beamColor` (`#FF5C39`); resolves through tactile dark editing hands onto orbital Earth and pure black `#010102` holding the flat white mark.

## Scene grammar (fractions of total film length D)

`structure.json` holds these exact spans and events. Cut every scene on exact 24 fps frame boundaries (`frame / 24`, full precision).

| # | Scene | Act | From | To | What | Template | Editing rules used (1–14) |
|---|---|---|---|---|---|---|---|
| 1 | Opening & Printout Collage | 1 | 0.0000 | 0.0821 | `#FDFDFA` white slit snapping open (`0.30 s`, `MotionBlur`), high-contrast 16 mm scrolling printout, then crisp 3x3 archival mosaic tiles popping in (`0.35 s` apart) under bold centered lit-word narration | `archive-montage.tsx` | 1 Pacing, 2 Beat sync, 10 Rhythm, 14 J-cut |
| 2 | Multi-Era History Montage | 1 | 0.0821 | 0.2761 | 7 clause-matched archival shots (`1.4–2.65 s` each): B&W 16 mm splicing hands, upright projector, warm sepia spinning reel machine, 1980s VHS reel-to-reel wide & close, cobalt `#112EB8` CRT EDL table, cyan retro CRT monitor | `archive-montage.tsx` | 1 Pacing, 4 Camera push, 5 Match position, 10 Rhythm |
| 3 | Dark Antique Bottleneck Map | 2 | 0.2761 | 0.3507 | Dark visible antique map (coastlines, place names, subtle paper folds) across 3 rapid stops: glowing white route draws (`expoOut`), bold crimson 35mm film splice/cut mark stamps (`backOut` + `MotionBlur`), wide-tracked uppercase label lands | `route-map.tsx` | 2 Beat sync, 5 Match cut, 8 Colour lead |
| 4 | White Square & Speaker Expand | 2 | 0.3507 | 0.4403 | Full frame shrinks (`0.36 s`, `expoOut` + `MotionBlur`) into centered `63%` square on `#FDFDFA` white with 4 rapid cyan clips of clicking hands & faders (audio dipped); grows back (`0.46 s`, `MotionBlur`) to full-frame person speaking | `square-window.tsx` | 4 Camera pull/push, 6 Read hold, 8 Colour lead, 13 Hold |
| 5 | Cameras, Screens & Night-Vision | 2 | 0.4403 | 0.5410 | Clause-matched rapid burst (`0.9–1.45 s` each): camera lens (`optics-red`), glowing screen room (`cyan-archive`), B&W `FIG. 2` splice patent plate, B&W sprockets, night-vision green hand, VHS pulleys into **0.58 s hard silence drop** | `archive-montage.tsx` | 1 Pacing, 2 Beat sync, 9 Silence before reveal, 10 Rhythm |
| 6 | Connected Neon Machine (The Turn) | 3 | 0.5410 | 0.7799 | One connected pure-black wireframe space over a parallax perspective grid floor linked by one travelling dotted beam: (1) studio microphone + spoken sentence -> live wave -> dotted beam; (2) beam scans 3 long shelves of 35mm film strips -> frames light up -> found moment locks & glows; (3) blade drops -> found clip lifts & snaps into multi-track timeline while neighbours close up -> caption & color strips land; (4) camera pulls back as timeline becomes film strip feeding a dual-reel cinema projector whose light carries into Scene 7 | `neon-diagram.tsx` | 3 Cause then result, 4 Pull back for scale, 7 Motion design, 8 Colour lead, 11 Sound bridge |
| 7 | Hands on Editing Desk Return | 4 | 0.7799 | 0.8582 | Tactile human hands on studio console keys, macro rotary dials, and dark switches showing manual control under bold lit-word narration | `archive-montage.tsx` | 10 Rhythm, 12 Callback to tactile craft, 14 J-cut |
| 8 | Orbital Earth & Quiet Mark End | 4 | 0.8582 | 1.0000 | Dark orbital Earth with bold callback line answering Scene 1 -> crossfade to curved blue-white Earth limb across bottom 22% -> flat white mark + wordmark fades in -> Earth dims smoothly to black holding the mark | `earth-endcard.tsx` | 4 Slow push, 9 Quiet decay, 12 Callback, 13 Hold the mark |

## Motion rules (with numbers)

- **Easing**: Never linear on entrances, transitions, or camera moves. Use `expoOut` (`1 - 2^(-10t)`) for opening slit (`0.30 s`), mosaic snaps (`0.14 s`), map route draws (`0.42 s`), square shrink (`0.36 s`), and razor blade drop; `backOut` (`c1 = 1.45–1.6`) for film splice stamp (`0.22 s`), found-frame lock brackets, and clip/caption/color track landings; cubic `easeInOut` for documentary pushes (`1.02 -> 1.10`), square grow-back (`0.46 s`), continuous connected camera glides in `neon-diagram.tsx`, and Earth crossfade (`0.85 s`).
- **No static holds**: Every archival shot carries `4–9%` documentary push/pan + `1–2 px` 16 mm gate weave; the connected neon machine glides continuously along its grid floor while the dotted beam travels at `240–270 px/s`, mic waves pulse, film frames scan, and projector reels rotate. Only deliberate editorial holds (slit closed, final mark hold `~1.5 s`) stay still.
- **Real `MotionBlur`**: Wrap fast full-frame moves ONLY (`fps={24}`, `shutter={180}`): opening white slit (`samples={20}`), map splice stamp (`samples={10}`), square shrink and grow-back (`samples={24}`).
- **Lit-word cadence**: Bold (`700`) words at `~4.2%` height enter on exact ElevenLabs timestamps (`0.10 s` fade-in); newest `2–3` words stay `100%` white, earlier words stay crisp at `72%` opacity over a soft dark radial scrim, and lines peel off cleanly left-to-right before cuts.

## Sound map

- **Voice**: One calm, serious documentary narrator via `plastic voice <project> "<line>" --engine elevenlabs --voice <id> --speed 0.97 --stability 0.58 --style 0.12`, one call per sentence, plain concrete language with zero hype. Read ElevenLabs word timestamps before locking cuts and lit-word `at` times.
- **Acts 1–2 Music (`0.000 -> 0.532 D`)**: Layered dark tense ambient pulse (`plastic music <project> tense` + low sub-drone pad), ducked `-10 dB` under speech. Dip an extra `-6 dB` during the white-square window (`0.351 -> 0.397 D`).
- **Silence Drop (`0.532 -> 0.541 D`)**: Hard `0.58 s` music silence right before the neon machine turn (`Rule 9`).
- **Acts 3–4 Music (`0.541 -> 0.988 D`)**: Clean futuristic calm ambient bed (`plastic music <project> calm` + airy harmonic pad + subtle beam hum during Scene 6), ducked `-10 dB` under speech, decaying smoothly across the final Earth limb.
- **SFX**: `whoosh` on opening slit, square shrink/grow, and projector return; sharp `hit` on the 3 map splice stamps and neon turn; crisp `click` synced to found-frame lock, blade cut + timeline clip drop, and caption/color snap; `riser` bridging into the turn; soft `ding` on the closing mark.
- **Mastering**: Export with `--target-lufs -14 --limiter-ceiling-dbtp -1` (-14 LUFS ±0.5, true peak `<= -1.0 dBTP`).

## Templates & CONFIG keys to set

Copy each template from `<project>/recipe/templates/` into `work/scenes/`, edit only its `CONFIG` block, bind stock media IDs, and test with `plastic code check work/scenes/<file> --width 1920 --height 1080 --fps 24 --duration <D> --sheet <png>` (and `--width 1080 --height 1920` for vertical). Always pass mid-frame timestamps `(frame + 0.5) / 24` to `plastic look --at`.

| Template | Role | Required `CONFIG` keys | Assets |
|---|---|---|---|
| `archive-montage.tsx` | Opening slit, multi-era aged footage, 3x3 collage, CRT/patent/NV/VHS/16mm looks, bold lit-word narration with soft dark scrim | `accent`, `openSlit`, `shots` (`start`, `end`, `asset`, `era`, `zoomStart`, `zoomEnd`, `printoutColumns`, `crtHeaderLeft`, `crtHeaderRight`, `crtRows`, `blueprintTitle`, `blueprintSubtitle`, `collage`), `lines` (`start`, `end`, `peelAt`, `litWindow`, `words`) | `clip0..clipN` |
| `route-map.tsx` | Dark visible antique map matched to each city's real geography (coastlines, place names, paper folds) + glowing white route + bold crimson 35mm film splice mark | `bg`, `routeColor`, `markColor`, `markStyle`, `accent`, `mapAsset`, `stops` (`start`, `end`, `label`, `mapAsset`, `mapTone`, `mapPosX`, `mapPosY`, `mapScale`, `routeD`, `crossX`, `crossY`, `labelY`) | `map0..mapN` (per-city) or `map` (world) |
| `square-window.tsx` | Shrink into centered square on `#FDFDFA` white, rapid cyan cuts inside, grow back to full frame, bold lit-word captions + soft scrim | `paperBg`, `shrinkDuration`, `growAt`, `growDuration`, `squareFraction`, `squareClips`, `skyAsset`, `squareLine`, `skyLine` | `sq0..sq3`, `sky` |
| `neon-diagram.tsx` | Connected 4-stage neon wireframe editing machine on parallax grid floor (Mic -> Film Shelves -> Blade & Timeline -> Cinema Projector) | `bg`, `accent`, `beamColor`, `wireCore`, `promptText`, `stage1Label..stage4Label`, `track1Label..track3Label`, `track2Badge`, `tScanStart`, `tCutStart`, `tPullbackStart`, `duration` | none |
| `earth-endcard.tsx` | Dark orbital Earth with bold callback line, crossfade to curved Earth limb + flat white brand mark & wordmark | `bg`, `accent`, `brandName`, `tagline`, `markPath`, `duration`, `limbAt`, `markInAt`, `earthDimStart`, `earthDimEnd`, `fadeOutStart`, `closingLine` | `earthFull`, `earthLimb` |

## Checklist of common failures

- **Mismatched pictures under narration.** Verify every clause shows its literal subject (no typewriter under the upright editing machine, no waves under timelines or manual control, no clouds under speaking).
- **Tiny or vanished captions.** Keep narration bold (`700`) at `~4.2%` height, dimmed words at `~72%` opacity, and a soft dark radial scrim behind text on light shots (paper, patent plates, bright squares, clouds).
- **Contradictory map labels or flat gray map.** Never leave an unrelated region's name (such as "Indian Ocean") behind a named city; bind a real map photo/crop for each stop (`mapAsset`, `mapPosX`, `mapPosY`, `mapScale`, `mapTone`) so the visible coastlines and place names match the city, and stretch levels before inverting so dark antique maps stay obsidian with clear silver engraving. Keep bright paper (`#D5D2C7`) + dark ink (`#191815`) and deep blacks (`contrast(1.52–1.62)`) in 0–6 s.
- **Unrelated sci-fi diagrams or tiny labels.** Keep the neon machine domain-accurate to the product in one connected space, recognizable without labels, with every label `>= 1.8%` of frame height.
- **Repeated stock clips, visible logos, or unverified claims.** Inspect every candidate at full size (reject branded software UIs or lenses); never reuse any clip; verify all dates in `work/shots.md` and note staged archive in `work/credits.txt`.
- **Hardcoded colours or clipped long names.** Test all 5 templates with `#E4572E` + `Quillhaven`, plus 3-letter and 14-letter names, at both `1920x1080` and `1080x1920`.

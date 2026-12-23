# Big-type manifesto reel: house style

Read `plastic docs editing-principles` first and lock the five lines in `work/glue.md` before cutting.

A 36 to 44 s stark black-and-white manifesto reel with a single vivid accent colour (`CONFIG.accent`, default `#F15E07`). Act 1 opens with a back-view walk into a backlit workshop, then cuts on every one or two spoken phrases across **at least four different silent people** (women and men of different ages and trades, each in a different well-lit place with light behind the shoulders, showing the named trade whenever a phrase names one, and keeping the final person for the hero word). Gigantic edge-to-edge uppercase display letters stand **behind** each person and hard-swap verbatim on every spoken phrase, losing at most one or two letters behind the silhouette. On the final hero word the person vanishes, leaving the word pinned across a rapid black-and-action strobe bridge before dropping through a `0.20 s` black breath into a relentless 40+-clip action burst (`0.15–0.45 s` cuts, motion against motion, shaking stills, VHF radio crackle and short filtered field voices, black frames as breath), ending on a dead-cold sudden stop on pure `#000000` with the mark in `CONFIG.accent`.

## Format

| Thing | Value |
|---|---|
| Frame | `1920x1080` (16:9) or `1080x1920` (9:16). All templates adapt cleanly to both shapes; in 9:16, multi-word cues break cleanly into stacked 2–3 line slabs inside phone safe margins (`5%` horizontal, `12%–82%` vertical). |
| Frame rate & length | `30 fps`, `36 to 44.4 s` (reference cut `44.367 s`, `1331 frames`). |
| Cuts | Frame-exact `frame / 30` boundaries (9 decimals). Zero crossfades; hard cuts only. |
| Export | H.264, `--bitrate 12`, stereo 48 kHz, `--target-lufs -14 --limiter-ceiling-dbtp -1`. |

## Type and colour

| Role | Font | Size & framing | Colour |
|---|---|---|---|
| Act 1 behind-subject type & strobe hero word | Montserrat 900 (`Montserrat, Inter, sans-serif`) | ALL CAPS, exact spoken words (never drop articles or break sentences), auto-fitted to `94–99%` of safe width (`lineHeight: 0.84–0.86`, `letterSpacing: -0.035em`), vertically lifted slightly (`paddingBottom: 8%` in 16:9) so letters cross head/neck rather than wide shoulders and lose at most 1–2 letters | `CONFIG.accent` (default `#F15E07`) |
| Closing wordmark + mark lockup | Playfair Display 600 (or brand face via `CONFIG.wordmarkFont`) + clean SVG `CONFIG.markPath` | Auto-fitted inside `78%` width (`16:9`) or `86%` width (`9:16`), stacking vertically on portrait if `brandName.length > 8` | `CONFIG.accent` on `#000000` |
| Footage world | All live footage & stills | High-contrast monochrome (`saturation: 0`, crisp shadows without mud, punchy highlights, animated 35mm grain via `bw-grain.glsl`) | Pure monochrome `#000000`–`#F2F2F2` |

Install fonts before rendering:
```sh
plastic fonts install "Montserrat" --styles 700,800,900
plastic fonts install "Playfair Display" --styles 400,600,700
```

## Pictures: stock only

Real Pexels stock video and stills via `plastic stock` only. Never use AI-generated images or video, never repeat a clip anywhere in the reel, and inspect every contact sheet at full size to reject sport logos, brand text, or watermarks.

- **Act 1 cast (at least 4 different silent people, ZERO moving lips)**: Open with someone seen **from behind** walking forward into a backlit workshop (`p_back`), then from `0.05 D` to `0.29 D` cut on every one or two spoken phrases across **at least four different silent people** — women and men of different ages and trades — each in a different place with enough bright light behind the shoulders for clean mattes and crisp silhouette contrast. Whenever a spoken phrase names a trade (e.g. welders, climbers, sailors, runners, surgeons), show that exact trade's person or workplace. Keep the last person for the closing hero phrase (`THEY BUILD`). Inspect 3 frames of every Act 1 clip to confirm nobody's lips move. Place them as native `<clip>` items with B&W high-contrast `colorGrade` (`saturation: 0`, medium framing `scale: 1.00–1.14` so shoulders never swallow the words), put transparent `behind-type.tsx` above them with `captionComposition={{ mode: "behind-subject", fallback: "front" }}`, and run `plastic mattes <project>`.
- **Act 2 burst (at least 40 distinct action clips + 3–4 high-texture stills)**: Kinetic hands-on craft and physical action (e.g. welders, blacksmiths, climbers, sailors, runners, dancers, carpenters, surgeons, ironworkers). **Thumbnail clarity rule: in every burst clip, the subject must be clear in one still frame at thumbnail size, unless it is a planned black frame.** Reject pitch-black or muddy clips, keep the Act 2 shader curve moderate (`blackLift: 0.025, gammaVal: 0.96, contrastVal: 1.34, vignetteAmount: 0.22`), and add per-clip `colorGrade` gamma/gain lift on any moody shot so no picture is lost in a third of a second. Pair directional motion against opposite motion across cuts and give every still handheld `shake` + slow `scale` push so nothing sits dead.

## Scene grammar (fractions of reel length `D = 44.367 s`)

| # | From | To | Dur (s) | Visual & motion | Template / tracks | Editing rules used (of the 14) |
|---|---|---|---|---|---|---|
| S01 | 0.000 | 0.050 | 2.233 | Back-view worker walking forward into backlit grainy B&W workshop; 8-frame clean entry then 3 giant orange verbatim phrase swaps behind them | `behind-type.tsx` (`behind-subject`) + `<clip>` + `bw-grain.glsl` | 2 Beat sync, 4 Camera (push-in), 8 Colour, 14 J-cut |
| S02 | 0.050 | 0.102 | 2.300 | Hard cut on phrase to silent woman craftsperson in sunlit workshop (bright windows behind shoulders); slow push-in (`1.01 -> 1.06`) with 2 verbatim phrase swaps | `behind-type.tsx` (`behind-subject`) + `<clip>` + `bw-grain.glsl` | 2 Beat sync, 4 Camera (push in), 5 Match cuts, 8 Colour |
| S03 | 0.102 | 0.171 | 3.067 | Rapid phrase cuts across named trades — silent welder, climber, sailor, runner, and surgeon — each in their own bright backlit setting | `behind-type.tsx` (`behind-subject`) + `<clip>` + `bw-grain.glsl` | 1 Pacing, 2 Beat sync, 5 Match cuts, 8 Colour, 10 Rhythm |
| S04 | 0.171 | 0.261 | 3.967 | Cut on phrase across 3 more silent makers (older craftsperson in bright workshop, woman engineer before steel trusses, medium-wide carpenter on the question); 2-line slabs framed so at most 1–2 letters sit behind each person | `behind-type.tsx` (`behind-subject`) + `<clip>` + `bw-grain.glsl` | 4 Camera (push in on key words), 6 Speed ramps (read time), 8 Colour |
| S05 | 0.261 | 0.292 | 1.400 | Hard cut to final silent worker (`scale 1.09 -> 1.14`, slight downward offset) with workshop light behind shoulders; music drops before the one-word hero answer held `0.97 s` behind them | `behind-type.tsx` (`behind-subject`) + `<clip>` + `bw-grain.glsl` | 2 Beat sync, 9 Silence, 13 Hold a shot |
| S06 | 0.292 | 0.319 | 1.200 | Person vanishes; giant accent hero word stays pixel-locked while BG strobes between `#000000`, B&W action, and 2-frame inverted negative flashes | `strobe-drop.tsx` (`clipA`, `clipB`) | 5 Match cuts (locked word), 7 Motion design, 10 Rhythm, 11 Sound bridges |
| S07 | 0.319 | 0.340 | 0.933 | Hero word cuts out; rapid 1-frame black strobes over shaking impact clip (`MotionBlur`), ending on a `0.20 s` pure `#000000` breath | `strobe-drop.tsx` | 2 Beat sync, 9 Silence (0.20 s breath), 10 Rhythm |
| S08 | 0.340 | 0.430 | 3.967 | Burst Ch. A (12 readable clips, `0.20–0.40 s` each): sparks, hammers, grinders; motion-against-motion cuts + whip directional blurs, 1-frame black cut out | Native `<clip>` track + `bw-grain.glsl` | 1 Pacing, 2 Beat sync, 6 Speed ramps, 10 Rhythm |
| S09 | 0.430 | 0.548 | 5.233 | Burst Ch. B (12 readable clips + 2 shaking stills, `0.20–0.45 s` each): daylight cliffs, ropes, chalk clouds, hands & metalcraft | Native `<clip>` / `<image>` + `bw-grain.glsl` | 1 Pacing, 4 Camera (scale contrast), 10 Rhythm, 11 Sound bridges |
| S10 | 0.548 | 0.554 | 0.300 | Dual black breath: `0.10 s` black -> `0.10 s` crisp bright structural flash clip -> `0.10 s` black | Native `<clip>` gap + `bw-grain.glsl` | 9 Silence, 10 Rhythm |
| S11 | 0.554 | 0.702 | 6.567 | Burst Ch. C (20 readable clips + 1 shaking still, `0.15–0.45 s` each): runners, sailors, sunlit studio dancers; rapid `1–2 frame` black strobe burst at `0.642–0.651` | Native `<clip>` / `<image>` + `bw-grain.glsl` | 1 Pacing, 5 Match cuts (motion vs motion), 10 Rhythm, 11 Sound bridges |
| S12 | 0.702 | 0.949 | 10.933 | Burst Ch. D (27 readable clips + 1 top-down shaking still): steelworkers, carpenters, sculptors, surgeons; cuts accelerate to `0.13–0.23 s` in final 1.4 s | Native `<clip>` / `<image>` + `bw-grain.glsl` | 1 Pacing, 2 Beat sync, 6 Speed ramps, 10 Rhythm, 11 Sound bridges |
| S13 | 0.949 | 1.000 | 2.267 | Sudden dead stop on pure `#000000` with centered `CONFIG.accent` mark lockup; zero motion, total silence after dry click-off | `mark-stop.tsx` | 2 Beat sync (stop on hit), 8 Colour, 9 Silence, 12 Callbacks (accent returns), 13 Hold a shot |

## Motion rules

- **Zero drift on cutouts**: Put `behind-type.tsx` (`transparent: true`) on a top track with `captionComposition={{ mode: "behind-subject", fallback: "front" }}` over native `<clip>` items graded directly with `colorGrade={{ saturation: 0, ... }}`, then run `plastic mattes <project>`. Because the cutout inherits the clip's exact `scale` keyframes and `colorGrade`, background and person stay 100% locked on GPU with zero drift.
- **Legible behind-subject placement**: Keep Act 1 people framed medium (`scale: 1.00–1.14`, never oversized tight torsos), lift text slightly in `behind-type.tsx` (`paddingBottom: 8%` in 16:9) so letters sit across the narrower head and neck, keep cues to 1–2 lines (splitting long clauses cleanly on spoken word boundaries instead of pushing short words into a 3rd bottom line behind the chest), and size each line independently (capped at `1.48x` harmonic ratio) so at most 1–2 letters sit behind any person.
- **Snap, never float**: Behind-subject phrases hard-swap on exact spoken word onsets with a tight 2-frame (`0.067 s`) `1.042 -> 1.000` cubic ease-out snap (`MotionBlur`, `samples={8}`, `shutter={140}` only on those 2 frames, 1 sample at rest).
- **Motion against motion**: In Act 2, alternate shot scale (macro <-> wide) and movement vector (left <-> right, strike down <-> pull up). Add native `directionalBlur` (`amount: 90–140`) on 4–6 key whip-cuts and `scale` punch-ins (`1.15 -> 1.03`, `expo-out`) on chapter entries.
- **No dead stills**: Every `<image>` still in Act 2 gets `shake={{ amount: 18, frequency: 18, rotation: 1.4, decay: 0 }}` plus a slow `scale` push (`1.08 -> 1.19`, `ease-out`) so edges never show and the frame feels violently alive.
- **True black breaths**: `bw-grain.glsl` checks `luma < 0.004` and outputs pure `(0, 0, 0, 1)` so `1–6 frame` black strobes and breaths stay pitch black without grey grain lift.
- **Absolute stillness on the stop**: `mark-stop.tsx` has zero animation after the cut at `0.949 D` — the sudden freeze from peak chaos is the payoff.

## Sound map

- **Act 1 (`0.00–12.97 s`)**: Direct, young, unhurried narrator (`plastic voice --engine elevenlabs`, ~38–46 words: two plain sentences, one question, one hero word) over a dark pulsing `140 BPM` low-end bed ducked `-9 dB`. Drop the bed cleanly for `0.45 s` right before the hero word, then land a tight sub-boom on the hero word.
- **Strobe drop (`12.97–15.10 s`)**: Hard VHF radio squelch burst + sharp percussive slams on each strobe flash; drop to near-silence across the `0.20 s` black breath (`14.90–15.10 s`).
- **Act 2 burst (`15.10–42.07 s`)**: Driving `140 BPM` layered industrial percussion + bass groove — start with `plastic music <project> tense --bpm 140` layered with clean 48 kHz industrial stems so it never sounds like a single flat loop (or try `plastic stock "dark electronic industrial" --audio --category music` as an alternative), dropping cleanly on the `24.30–24.60 s` black breaths. Place 5–6 short ElevenLabs field callouts (20–35 words total) through VHF bandpass EQ (`highPass 480 Hz`, `peak 1900 Hz +10 dB q=1.5`, `lowPass 2500 Hz`) framed by crisp VHF squelch-in/squelch-out clicks and subtle static crackle.
- **Sudden stop (`42.07–44.37 s`)**: Hard cut of all music and percussion on `42.07–42.10 s` (15–20 ms anti-click ramp), one dry radio mic-release click + muted thump at `42.10 s`, then pure silence to the end.
- **Master**: Export with `--target-lufs -14 --limiter-ceiling-dbtp -1`.

## Templates

Copy `<project>/recipe/templates/` into `work/`, edit only the `CONFIG` block in each TSX file, and check every graphic at your target shape (`1920x1080` and/or `1080x1920`) with `plastic code check`.

| Template | Role | Key `CONFIG` fields | Assets |
|---|---|---|---|
| `behind-type.tsx` | Act 1 transparent giant behind-subject accent capitals (paired with native `<clip>` + `captionComposition={{ mode: "behind-subject" }}` + `plastic mattes`) | `accent`, `transparent`, `fontFamily`, `fontWeight`, `duration`, `cues` | none (optional `bg` / `person` for standalone check) |
| `strobe-drop.tsx` | Locked hero-word strobe bridge + negative flash + stutter drop + `0.20 s` black breath | `accent`, `heroWord`, `fontFamily`, `duration`, `wordEndFrame`, `breathStartFrame`, `pattern` | `clipA`, `clipB` (2 high-impact action clips) |
| `bw-grain.glsl` + `shaders.json` | GPU monochrome high-contrast film grade + animated 35mm grain + vignette | `blackLift`, `gammaVal`, `contrastVal`, `grainAmount`, `vignetteAmount` | Placed on top `<shader>` track over Act 2 clips |
| `mark-stop.tsx` | Sudden stop pure-black end card with auto-fitted accent mark + wordmark | `accent`, `bg`, `brandName`, `markPath`, `wordmarkFont`, `wordmarkWeight`, `layout` | none |

## Common failures checklist

- **One static person for all of Act 1**: Holding a single portrait for 10 seconds stalls the build. Cut on every one or two phrases across at least 4 distinct silent people (women and men, different ages and trades, different backlit places), matching each named trade and saving the final person for the hero word.
- **Lip-sync mismatch in Act 1**: Using stock footage of someone talking creates uncanny lip mismatch with the narrator. Inspect 3 frames of every Act 1 clip to verify nobody's lips move.
- **Unreadable text behind wide shoulders or dropped words**: Dropping articles (`STEP OFF SIDELINES`) breaks grammar, and pushing short words down behind a wide chest hides too many letters. Show spoken words verbatim, split long phrases into 2-line cues, keep subjects medium or slightly offset, and verify every cue loses at most 1–2 letters.
- **Nearly black or muddy clips in the burst**: Dark room footage crushed by a heavy B&W grade becomes unreadable in a third of a second. Audit one midpoint still of every burst clip at thumbnail size — every non-black clip must read instantly. Raise per-clip gamma/gain or replace dark clips.
- **Matte flicker or dark halo**: Picking dark, cluttered backgrounds behind Act 1 people causes person-matte edge chatter. Pick bright light behind the shoulders, inspect consecutive frames with `plastic look`, and keep cuts on exact phrase frames.
- **Sport logos or brand marks in the burst**: Runners' shoes, jerseys, power tools, and helmets often show logos. Inspect every contact sheet at full size before downloading; never reuse any clip twice.
- **Clipped giant text on long words or 9:16**: Hardcoding pixel font sizes breaks on 14-letter words or narrow portrait frames. Keep `behind-type.tsx` and `mark-stop.tsx` auto-measure sizing intact and verify both `1920x1080` and `1080x1920` with `plastic code check`.
- **Grey lifted black breaths**: Adding grain blindly over `#000000` gaps turns black breaths muddy grey. Keep the `luma < 0.004` pure-black guard in `bw-grain.glsl`.
- **Music bleeding into the sudden stop**: Leaving reverb or percussion running past `0.949 D` ruins the freeze-frame punch. Hard-cut all music and percussion on the exact stop frame, leaving only a dry 0.25 s click-off into silence.

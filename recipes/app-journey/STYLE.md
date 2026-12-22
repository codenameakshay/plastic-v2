# App journey: house style

Read `plastic docs editing-principles` first and lock the five lines in `work/glue.md` before cutting.

A calm Mac-app interface that unfolds into a real coastal trip (1920x1080, 30 fps, 36.8 s; templates also adapt to
1080x1920). A paper-white calendar opens on a soft wobbling accent date blob, pulls back to a close-framed calendar whose
large numbers run off the edges, slides the accent dot across four days while a real top-track barrel-lens shader
(`shaders/lens-warp.glsl`) bends the whole picture outward, and opens the chosen day into a tilted square trip photo.
A dark "Most Visited places" list slides in, whip-pans to a big coastal preview, and swaps to a bold hero Place Card
with a daylight talking clip of travel friends and an accent highlighter sweep. The card shrinks into one square on thin
grid lines, pops into a living wall of unique clips (at least 8 moving, none repeated) with macOS traffic-light dots,
and follows a brand-accent map pin across the wall into the `o` of a half-frame-width destination word (`point`), where
the pin matches the size of the letter `o`. Under the curved lens shader, the pin launches along an accent route ribbon
with speed lines, opens into a road/scooter clip, tilts into a 3D receding road while flattening like a coin on the road,
and pulls back into a dark social post whose caption types on with an accent glow on the next stop. The navigation pin
threads the eye across every cut.

## Format

| Thing | Value |
|---|---|
| Frame | 1920x1080 (16:9), 30 fps. All 5 TSX templates and `lens-warp.glsl` also adapt cleanly to 1080x1920 (9:16). |
| Length | About 36.8 s (1104 frames at 30 fps): 33.13 s of picture followed by a 3.67 s black tail while the music resolves. |
| Export | H.264, `plastic export <project> final.mp4 --size 1920x1080 --fps 30 --bitrate 12 --target-lufs -14 --limiter-ceiling-dbtp -1` (`1080x1920` for vertical). |

## Pictures: stock only

- **Real Pexels stock photos and video only.** Never use AI-generated images or video.
- Build one believable trip with matching daylight and terrain (coastal cliffs, turquoise cove, sunset viewpoint,
  daylight travel friends looking at the camera, POV scooter road).
- Search Pexels with concrete framing words (`plastic stock "<subject action setting>" --video --aspect wide --sheet ...`),
  inspect every contact sheet before choosing, and save every credit line in `work/credits.txt`.
- **Daylight friends clip:** `talkingClip` (and the matching `centerClip` tile on the wall) must show real daylight
  travel friends smiling or talking toward the camera — never a dark bar or indoor nightlife clip.
- **Living unique wall:** bind at least 8 distinct looping video clips on the wall (`centerClip`, `viewpointClip`,
  `clip1..clip8` = 10 moving videos in the reference build) plus distinct stills for outer slots (`clip9..clip12`).
  **Never repeat a clip or photo twice on the wall.**

## Type and colour

| Role | Font & Weight | Size (% of frame H) | Colour |
|---|---|---:|---|
| Calendar header (`dateHeader`) | Plus Jakarta Sans 700 | 5.9% | `#1a1a1a` |
| Calendar weekday & muted labels | Plus Jakarta Sans 500 | 5.5% | `#949494` |
| Calendar day numerals (close-framed) | Plus Jakarta Sans 500–600 | 6.7% (pre-lens; ~10% under lens) | `#1a1a1a` (white in accent dot) |
| Dark sidebar heading & distances | Plus Jakarta Sans 500 | 2.0–2.6% | `#7e7e7e` |
| Sidebar place names | Plus Jakarta Sans 500–600 | 2.9% | `#d4d4d4` / `#ffffff` |
| Place Card title & highlighter | Plus Jakarta Sans 600 | 4.8% (grows ~1.3x on punch-in) | `#1a1a1a` over `CONFIG.accent` |
| Destination prefix (`placePrefix`) | Plus Jakarta Sans 700 | 3.9% (pre-lens) | `#9a9a9a`, tracked |
| Hero o-word (`oWordBefore` + `o` + `oWordAfter`) | Plus Jakarta Sans 800 | ~48% of frame **width** post-lens (scales for longer words); pin = `o` height | `#ffffff` (accent pin = `o`) |
| Social handle & typing caption | Plus Jakarta Sans 500–700 | 2.8–3.2% | `#f5f5f5` / `#eaeaea` |

Install both families before rendering so Chromium never falls back to system fonts:
`plastic fonts install "Plus Jakarta Sans" --styles 400,500,600,700,800`
`plastic fonts install "Inter" --styles 400,500,600,700,800`

### Palette

| Token | Default | Role |
|---|---|---|
| Paper white | `#f3f3f3` | Calendar and Place Card surface (`CONFIG.paperBg`) |
| Pure white | `#ffffff` | Clip wall, grid canvas, and 3D route card (`CONFIG.bg`) |
| Calendar accent | `#f50a0a` | Opening wobbling blob and sliding date dot (`calendar-lens.tsx` `CONFIG.accent`) |
| Pastel schedule pills | `#a8e4ef`, `#a6b2f0`, `#f2d3a8`, `#c4eb9b` | Subtle calendar schedule items (`CONFIG.rows`) |
| Dark UI surface | `#1d1d1d` | Sidebar, dark o-word tile, and social post (`CONFIG.darkBg` / `CONFIG.darkTile`) |
| Dark UI highlight | `#363636` | Active row in Most Visited places (`CONFIG.darkHighlight`) |
| Place Card accent | `#f5e358` | Highlighter sweep, Saved bookmark, and avatar frame (`places-card.tsx` `CONFIG.accent`) |
| Brand route/pin accent | `#0472fb` | Lead-eye colour across `clip-wall`, `route-ribbon`, and `social-post` (`CONFIG.accent`; lighter ribbon, glossy puck dome, shadow, and verified badge derive automatically from `CONFIG.accent`) |
| Destination glow accent | `#96f016` | Final glow on the next destination (`social-post.tsx` `CONFIG.glowAccent`; bright text tint derives automatically) |

## Curved lens shader (`shaders/lens-warp.glsl`)

Copy both `lens-warp.glsl` and `shaders.json` from `<project>/recipe/templates/` into your project's `shaders/` folder. Put `<shader>` items on the **top video track** (`id="lens"`) above the scenes track using `template: "shaders/lens-warp.glsl"` with `params: { strength: 0 }` (also supplied as defaults by `shaders/shaders.json`) and `paramKeyframes` (see `plastic docs shader`). The shader applies radial barrel distortion normalized to the frame corners so everything underneath — grid lines, numerals, clip tiles, viewpoint window, accent ribbon, and speed lines — bends outward strongest at the edges with zero black borders:

| Placement | Global time (s) | Fraction of D | `strength` ramp (item-local seconds) | Visual target |
|---|---:|---:|---|---|
| Calendar & early sidebar | `2.5` – `8.0` | `0.068` – `0.217` | `0.0 -> 1.35` (by `0.9s`), hold to `3.3s`, ramp down `0.28` (`4.5s`) `-> 0.0` (`5.5s`) | Strong 5-column calendar dome at `3.5s`, straightening flat before centered Place Card |
| Wall & viewpoint | `20.0` – `23.0` | `0.543` – `0.625` | `0.0 -> 0.42` (`1.5s`) `-> 1.15` (`2.3s`) `-> 1.05` (`3.0s`) | Subtle curve on hero wall pair at `21.5s`, bold fisheye bulge on viewpoint push at `22.2s` |
| Route ribbon | `23.0` – `28.0` | `0.625` – `0.761` | `1.05` (`0.0s–0.8s`) `-> 1.20` (`3.3s`) `-> 0.78` (`4.4s`) `-> 0.0` (`5.0s`) | Curved destination panel (`23.8s`), bowed accent ribbon & speed lines (`26.3s`), flat for 3D tilt (`28.0s+`) |

## Scene grammar (fractions of reel length D = 36.8 s)

`structure.json` holds the same timeline as data.

| # | Scene | From | To | What happens | Template | Editing principles used |
|---|---|---|---|---|---|---|
| 1 | Calendar Lens | 0.000 | 0.132 | Opens close on soft wobbling accent date blob (`0–0.3s`), pulls back to close-framed paper-white calendar running off edges; accent dot slides 4 days right as top-track `lens-warp.glsl` ramps up (`2.5s+`); chosen day morphs into a square trip photo that tilts and settles. | `calendar-lens.tsx`, `lens-warp.glsl` | Cut long tasks, Land on the beat, Pull back for scale, Speed ramps, Change the shape / keep the material |
| 2 | Places & Card | 0.132 | 0.400 | Dark sidebar slides in over curved calendar; `lens-warp.glsl` ramps flat by `8.0s` as whip-pan shifts list left and reveals preview; highlight glides up and swaps to large hero Place Card; list exits and card centers; photo hard-cuts to daylight travel friends looking at camera; accent highlighter sweeps place name as card punches in; card shrinks into a single centered tile. | `places-card.tsx`, `lens-warp.glsl` | Land on the beat, Show the click then result, Push in on key words, Match the shape across the cut, Keep one beat, Move the sound with the object |
| 3 | Clip Wall & Pin | 0.400 | 0.630 | Centered square clip tile with macOS traffic-light dots grows thin `#cbcbcb` grid lines; 13 more unique clips (10 moving videos total, zero repeats) pop in tile by tile; accent map pin with direction arrow flies over the wall and lands in a dark tile as the `o` in the destination word (pin = size of `o`); `lens-warp.glsl` ramps up (`20–23s`) as camera pushes into neighbouring viewpoint tile, then whip-pans right onto the destination word. | `clip-wall.tsx`, `lens-warp.glsl` | Cut long tasks, Follow the cursor / push in, Match the shape across the cut, Build type from the pin, Lead the eye with one color, Keep one beat |
| 4 | Route Ribbon | 0.630 | 0.784 | Destination word sits on a curved horizontal accent route ribbon under `lens-warp.glsl` (`23–28s`) inside letterbox bars; accent pin launches rightward with speed lines as letters whip off left; pin scales open to show the road/scooter traveller inside the circle while letterbox bars retract; lens ramps flat by `28.0s` as ribbon tilts diagonally (`-28 deg`) and pitches into a 3D receding road while the traveller circle flattens like a coin (`scaleY 1.0 -> 0.42`) into a glossy accent puck. | `route-ribbon.tsx`, `lens-warp.glsl` | Land on the beat, Carry motion across the cut, Change the shape / keep the material, Lead the eye with one color, Move the sound with the object |
| 5 | Social Post | 0.784 | 0.900 | 3D accent route road + flat coin puck pulls back into a rounded photo attachment inside a dark `#1d1d1d` social post; caption types character-by-character; camera punches in on beat and tracks rightward following the typing cursor; next destination blooms with `glowAccent` and holds for one full beat before cutting clean to black. | `social-post.tsx` | Show the UI, Pull back + follow cursor, Match the shape across the cut, Drop the sound before the reveal, Frame the offer with the first shot, Hold the big word for a beat |
| 6 | Outro Tail | 0.900 | 1.000 | Hard cut to black at `0.900 D` while the music groove resolves and fades smoothly to silence. | none | Drop the sound before the reveal, Audio leads the cut |

## Motion rules

- **No linear motion.** Use `easeOutExpo` for pull-backs and punch-ins, `easeInOutCubic` for whip-pans and 3D tilts,
  `easeOutBack` (`c1 = 1.35–1.65`) for tile pops and circle-to-photo opens, and `easeInCubic` for rapid exits.
- **Keep every frame alive.** Even during reading holds (calendar settled, Place Card talking clip, viewpoint hold,
  final destination glow), add a slow `0.02–0.08` camera drift so no shot freezes dead for more than ~0.4 s.
- **Real directional `MotionBlur` only on fast moves.** Wrap scenes in `<MotionBlur time={time} shutter={fastMove ? 180 : 0} samples={8} />`
  so fast slides, whip-pans, card shrinks, pin flights, and ribbon launches smear naturally while calm moments stay razor sharp.
- **Real GPU barrel distortion via `<shader>`.** Author calendar, wall, and ribbon geometry cleanly flat in TSX and let
  top-track `shaders/lens-warp.glsl` bend the entire composite uniformly. Account for the shader's corner-safe center
  magnification (`1 + 0.5 * strength`) when calibrating font and cell scales.
- **Coin-flat puck on 3D road.** Keep the traveller/puck in a screen-space layer over the 3D tilted road and squash it
  orthographically (`scaleY: 1.0 -> 0.42`) while orbiting the directional arrow to `-90 deg`, avoiding close-plane CSS
  perspective stretching that turns circles into tall eggs.

## Sound map

No voiceover. Rhythm comes from one clear musical pulse plus tactile UI sounds:

- **Music bed:** upbeat chill funk/indie instrumental (`plastic stock "funk groove" --audio --category music`, or `plastic music <project> upbeat` if Openverse rate-limits), aligned so beat 1 hits `t = 0.00 s`. Runs full length (`0–36.8 s`), dips briefly (`-7 dB`) at `0.775 D` just before the social-post reveal, and fades smoothly across the final `3.67 s` black tail.
- **Paper & sweep sounds:** `plastic stock "paper flip page turn" --audio` on calendar pull-back (`0.002 D`), accent dot slide (`0.045 D`), highlighter sweep (`0.346 D`), and grid lines drawing (`0.410 D`).
- **Whooshes:** `plastic stock "whoosh swish transition" --audio` (or `plastic sfx <project> whoosh`) leading every sidebar slide, whip-pan, shrink, pin launch, ribbon launch, 3D tilt, and social pull-back by `0.04–0.08 s`.
- **UI clicks & typing:** `plastic stock "mouse click" --audio` (or `plastic sfx <project> click`) on date land, photo open, list row swap, talking clip cut, wall pops, pin landing in `o`, word reveal, and destination glow; soft click bed under caption typing (`0.795–0.876 D`).
- **Loudness:** normalize/limit on export to `-14 LUFS` and `-1 dBTP`.

## Templates & CONFIG keys to set

Copy the 5 TSX templates from `<project>/recipe/templates/` into your project's `work/` folder and both `lens-warp.glsl` and `shaders.json` into `shaders/`, edit only `CONFIG`, and test each TSX file with `plastic code check <file> --width <W> --height <H> --fps 30 --duration <D> --sheet <png>` (omit `--frames`, which must be at least 6, or pass `--at`). When assembling `timeline.tsx`, write exact 9-decimal floats (`frame / 30`, e.g. `4.866666667`, `14.733333333`) or pass `--eval` to `plastic source check` / `plastic source apply` if using arithmetic expressions like `146 / 30`. When inspecting rendered frames with `plastic look --at`, always pass mid-frame times `(frame + 0.5) / 30` so timestamps never floor down to the previous frame.

| Template | Role | Required `CONFIG` keys | Assets / Params |
|---|---|---|---|
| `lens-warp.glsl` + `shaders.json` | Top-track barrel-lens distortion shader and its default param manifest | — | `strength` (`0.0` flat to `1.35` bulge) |
| `calendar-lens.tsx` | Wobbling accent blob, close-framed calendar, dot slide, tilted photo settle | `accent`, `dateHeader`, `weekdayHeader`, `weekdays`, `rows`, `startCol`, `targetCol` | `dayPhoto` |
| `places-card.tsx` | Dark sidebar, whip-pan preview, Place Card swap, talking clip, highlighter, shrink | `accent`, `sidebarTitle`, `saveLabel`, `savedLabel`, `directionsLabel`, `thingsToDoLabel`, `weekdays`, `rows`, `targetCol`, `places`, `previewIndex`, `heroIndex`, `heroTitle`, `heroSubtitle`, `heroDist` | `dayPhoto`, `thumb0..3`, `avatar`, `talkingClip` |
| `clip-wall.tsx` | White grid lines, unique clip wall (`>=8` moving videos), flying accent pin lands as `o`, viewpoint push, whip-pan | `accent`, `recLabel`, `placePrefix`, `oWordBefore`, `oWordAfter` | `centerClip`, `viewpointClip`, `clip1..12` |
| `route-ribbon.tsx` | Destination word on horizontal accent ribbon, speed lines, traveller circle, diagonal + 3D road tilt with coin-flat puck | `accent`, `placePrefix`, `oWordBefore`, `oWordAfter` | `travellerClip` |
| `social-post.tsx` | 3D road + coin puck pulls into dark social post, typing caption with cursor pan, glow | `accent`, `glowAccent`, `handle`, `followLabel`, `timestamp`, `captionPrefix`, `nextDestination` | `avatar` |

## Checklist of common failures

- **Flat picture missing the curved lens.** Copy both `lens-warp.glsl` and `shaders.json` into `shaders/` and place `shaders/lens-warp.glsl` on the top video track at `2.5–8 s`, `20–23 s`, and `23–28 s` (with `params: { strength: 0 }` and `paramKeyframes`); run `plastic source check` to verify GLSL preflight.
- **Repeated or static wall tiles.** Every tile slot (`centerClip`, `viewpointClip`, `clip1..clip12`) must bind a distinct media asset, with at least 8 looping videos (`{ src, in, loop: true }`).
- **Dark nightlife talking clip.** Verify `talkingClip` shows bright daylight travel friends looking toward the camera.
- **Tall egg puck on 3D tilt.** Never put the circular puck inside a steep low-perspective `rotateX` container; flatten it orthographically (`scaleY 1.0 -> 0.42`) in screen space so it lies flat like a coin on the road.
- **Mismatched calendar state across scenes 1 & 2.** Keep `weekdays`, `rows`, and `targetCol` identical between `calendar-lens.tsx` and `places-card.tsx`.
- **Weekday mismatch on calendar.** Check that the day number under the accent dot matches `weekdayHeader` and column (`Sun`–`Sat`).
- **Missing space before glowing destination.** Set `whiteSpace: "pre"` on the caption prefix span inside a flex container so `"Otw to "` never collapses.
- **Frame-boundary flooring on `plastic look`.** Pass mid-frame times `(frame + 0.5) / 30` to `plastic look --at`.
- **Jump at scene handoffs.** Keep `calendar-lens` end framing, `places-card` start calendar, `clip-wall` end destination word scale, `route-ribbon` end 3D coin puck, and `social-post` start 3D coin puck pixel-matched.
- **AI images or real brand names.** Use Pexels stock only and neutral invented place names and handles.

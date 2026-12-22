# Dark orbit: house style

A 13-second, 60 fps product launch reel set in a black, glowing, tilted 3D world. Round feature tokens sweep along an oversized shallow-focus dial past a small clapperboard character, fly off the ring into orbit around a thick metallic glass phone, guide the viewer from a chat prompt into a large high-contrast live product screen, snap from tokens into heavy tilted type, and rocket through the tagline on two thin flickering light streaks before a calm closing wordmark.

Read `plastic docs editing-principles` first and lock your five glue lines (`work/glue.md`) before touching a template.

## Signature rule: line art for motion, colour for rest

Every fast camera spin, whip, or 3D tilt flips the entire scene instantaneously to a glowing brand-accent wireframe ("X-ray mode"). The instant the move lands on the beat, the exact same geometry snaps back to full colour. Never crossfade between X-ray and colour: always hard-switch on the exact frame the move starts or lands.

## Character (`CONFIG.character`)

Every character scene (`token-dial.tsx`, `phone-orbit.tsx`, `xray-chat.tsx`, `xray-drop-screen.tsx`, `mascot-flythrough.tsx`) defines the character in one `CONFIG.character` object (`viewBox`, `bodyPath`, `topBarPath`, `stripesPath`, `hinge`, `eyes`). The default character is a small clapperboard: a rounded rectangle body, a striped top bar hinged on the left that opens and shuts when it lands or talks, and two round eyes that blink. Swap `CONFIG.character` to substitute any custom SVG mark without touching scene logic.

## Format

| Thing | Value |
|---|---|
| Default frame | `1920x1280` (3:2), `60` fps, `780` frames (`13.000` s). |
| Other shapes | Every template scales automatically to `1920x1080` (16:9) and `1080x1920` (9:16). |
| Timeline layout | One video track (`scenes`) with seven back-to-back `<code>` items on exact 60 fps boundaries (`frame / 60`). Never overlap two code graphics on the same frame. |
| Export | H.264, `--fps 60 --bitrate 12`, stereo 48 kHz, `-14` LUFS. |

## Type and colour

| Role | Font | Weight | Size (% of short side) | Colour |
|---|---|---|---|---|
| Wordmark & heavy tilted headline | `Plus Jakarta Sans` | `800` | `10.8%` (wordmark), `17.8%` (tilted slam) | `#FFFFFF` |
| Chat bubbles, product UI, tagline | `Inter` | `500`–`700` | `1.6%`–`4.0%` (`6.7%` odometer counter) | `#FFFFFF` / `#F2F3F7`, secondary `#C2C6D0`–`#B0B5C2` |
| Dial token names & UI telemetry | `JetBrains Mono` | `500`–`700` | `1.2%`–`2.3%` | Bright tint of `CONFIG.accent` active, `#B6BBC6` UI sub-labels |

Install the fonts before rendering so Chromium does not fall back to system fonts:

```sh
plastic fonts install "Plus Jakarta Sans" --styles 400,500,600,700,800
plastic fonts install "Inter" --styles 400,500,600,700,800,900
plastic fonts install "JetBrains Mono" --styles 400,500,700
```

| Token | Value | Job |
|---|---|---|
| Canvas | `#000000` | Pure black void. Never lighten the background with wide accent fog; keep glow tight to the lines and active subject. |
| Hero accent | `CONFIG.accent` (default `#1CF572`) | The single leading brand colour: tight app icon glow, drawing waveform, positive metrics, FAB, thin light streaks, tagline badge. Setting `CONFIG.accent` automatically recolours all X-ray strokes, glows, character tints, active labels and trails. |
| X-ray stroke | Derived from `CONFIG.accent` (optional `CONFIG.xray` / `CONFIG.xrayDim`) | Crisp glowing line-art outlines during fast 3D moves over a deep dark-accent translucent interior. |
| Character fill | Derived from `CONFIG.accent` (optional `CONFIG.characterColor`) | Clapperboard character body fill in resting scenes, with dark-accent stripes and round eyes. |
| Titanium phone & glass | `#0A0B0D` / `#191B20` | Extruded metallic edge (`#747B88`–`#25282E` gradient) behind the front glass, bright lit top-left rim (`rgba(242,246,255,0.78)`), and one soft diagonal glass reflection. |

## Scene grammar (fractions of D)

`structure.json` holds the same slots as data. At `D = 13.000 s` and `60 fps`, every join lands on an exact frame (`n / 60`).

| # | Scene | From | To | Duration (s) | Mode | What happens | Template | Rules used |
|---|---|---|---|---|---|---|---|---|
| 1 | Token dial | `0.000` | `0.1462` | `1.90` | Colour -> X-ray at `0.78 s` | Oversized tilted 3D dial of 8 round feature tokens sweeps past the small clapperboard character (only the active token is sharp; neighbors fall rapidly into bokeh). Flips to accent X-ray on fast spin; in the final 6 frames (`1.80–1.90 s`), tokens break off the ring at speed toward lower-right. | `token-dial.tsx` | 1, 2, 6, 7, 8, 10, 11 |
| 2 | Phone orbit | `0.1462` | `0.2654` | `1.55` | Colour | Snaps to full colour: tokens arrive from upper-left moving down-right in the first 8 frames (`0.00–0.133 s`) into a shallow-DOF orbit around a thick metallic glass phone (~80% frame width, completely inside frame); clapperboard hops across and claps on landing; chat pill enters. | `phone-orbit.tsx` | 2, 4, 5, 6, 8 |
| 3 | X-ray spin & chat | `0.2654` | `0.4000` | `1.75` | X-ray -> Colour at `0.65 s` | Accent wireframe chat bubble and thick phone top bezel spin upright; snaps to full colour for user prompt + AI reply with talking clapperboard character; prompt whips off top leaving character + action token. | `xray-chat.tsx` | 2, 3, 5, 6, 11, 13 |
| 4 | X-ray drop & screen | `0.4000` | `0.6038` | `2.65` | X-ray -> Colour at `0.88 s` | Action token and clapperboard drop into the thick tilted X-ray phone card slot; snaps to full colour as the enlarged phone (~94% height, metallic frame, high-contrast labels) pulls back, odometer rolls up, accent waveform draws and steps list fades in; phone whips down into 4 centered tokens. | `xray-drop-screen.tsx` | 1, 2, 3, 4, 7, 8, 11 |
| 5 | Tilted token type | `0.6038` | `0.6846` | `1.05` | Colour | 4 centered tokens tilt `-30 deg` into heavy white display type whose trailing letters are cycling tokens before snapping cleanly into bold letters on the beat (`0.35 s`) and holding `0.70 s`. | `tilted-tokens-type.tsx` | 2, 5, 7, 13 |
| 6 | Character fly-through | `0.6846` | `0.8077` | `1.60` | X-ray -> Colour at `0.38 s` | Tilted accent X-ray word unwinds flat; line splits open while mini tokens flash in the gap; clapperboard character blasts through on two thin flickering accent light streaks (~1.45 body lengths) as camera closes in (`2.46x`) and banks (`-44 deg`) with directional motion smear on both words. | `mascot-flythrough.tsx` | 4, 6, 7, 8, 11 |
| 7 | Tagline & wordmark | `0.8077` | `1.0000` | `2.50` | X-ray -> Colour at `0.60 s` | Tilted accent X-ray tagline sweeps level; music drops for a calm `0.90 s` hold on the centered white tagline + accent badge; hard cut on beat (`1.50 s`) to the centered bold wordmark. | `tagline-wordmark.tsx` | 2, 8, 9, 12, 13 |

### How the 14 editing rules map to this style

1. **Pacing (Scenes 1, 4):** Skip menus and setup; jump straight from dial selection to finished project stats.
2. **Beat sync (Scenes 1–5, 7):** Every X-ray spin starts early and lands flat in full colour on a 125 BPM beat; motion halts cleanly on the hit.
3. **Product demos (Scenes 3, 4):** Show the chat prompt and reply before the live project screen result.
4. **Camera (Scenes 2, 4, 6):** Frame the tilted phone at ~80% width, pull back from the hero card to ~94% phone height, and push tight (`2.46x`) into the `-44 deg` chase bank beside the flying character.
5. **Match cuts (Scenes 2, 3, 5):** The incoming white chat pill carries from Scene 2 into Scene 3; character + token carry from Scene 3 into Scene 4; the 4 exit tokens carry from Scene 4 into Scene 5.
6. **Speed ramps (Scenes 1, 2, 3, 6):** Tokens accelerate off the dial in the final 6 frames (`1.80–1.90 s`) and decelerate from the same direction into orbit across the first 8 frames (`1.90–2.03 s`); fast X-ray spins stop flat when words need reading.
7. **Motion design (Scenes 1, 4, 5, 6):** One clapperboard character (`CONFIG.character`) and one set of 8 circular tokens transform across every scene while keeping the same material.
8. **Colour (Scenes 1, 2, 4, 6, 7):** One bright brand accent (`CONFIG.accent`, default `#1CF572`) leads the eye on pure `#000000` black with tight, controlled glow.
9. **Silence (Scene 7):** Drop the beat at `11.08 s` before the calm centered tagline, then hit once on the final wordmark at `12.00 s`.
10. **Rhythm (Scene 1):** Uneven scene lengths (`1.05 s` to `2.65 s`) all lock to one steady 125 BPM pulse (`0.48 s` per beat).
11. **Sound bridges (Scenes 1, 3, 4, 6):** Filtered X-ray whooshes pan across each spin and resolve right on the colour snap.
12. **Callbacks (Scene 7):** The closing wordmark answers the glowing brand icon on the glass phone from Scene 2.
13. **Hold a shot (Scenes 3, 5, 7):** Hold the chat exchange (`0.85 s`), the heavy tilted headline (`0.70 s`), the calm tagline (`0.90 s`) and the wordmark (`1.00 s`) so every line reads once at normal speed.
14. **J-cut:** Not used (this style has no spoken narration; sound bridges play the same anticipatory role).

## Motion rules

- **Easing:** Use `expo-out` (`1 - 2^(-9u)`) for landings, `back-out` (`c1 = 1.15–1.25`) for stepped dial clicks and snapped letters, `cubic-in` for the 6-frame dial fling, `cubic-out` for the 8-frame orbit arrival, and `expo-in` (`2^(9u - 9)`) for whip exits.
- **MotionBlur:** Wrap fast spins, whips, dial-to-phone handoff, token drops, and flight in `MotionBlur` from `plastic/motion` with `fps={fps || 60}`, `shutter={180}`, `samples={8}` at 60 fps.
- **Depth of field & directional smear:** Keep sharp focus strictly on the active dial slot (`dist < 0.34`) and ramp blur steeply (`up to 26 px` colour / `18 px` X-ray) across neighboring tokens and ticks. During the banked flight, blur the split words along the flight axis with stacked directional smear taps plus optical DOF blur.
- **Tight glow discipline:** Keep root backgrounds pure `#000000`. Never place giant ambient accent radial fog behind objects; confine halos tightly (`8–16 px` box-shadow, `0.12–0.24` alpha) close to glowing lines and icons.
- **Device depth:** Render every 3D phone with 5 offset extruded metallic chassis layers behind the front glass, hardware side buttons, a bright top-left specular rim, and one soft diagonal reflection on the glass.
- **SVG attributes:** Put `strokeWidth`, `strokeLinecap`, `strokeLinejoin`, `strokeDasharray`, `strokeDashoffset`, and `textAnchor` inside `style={{ ... }}`, never as raw camelCase JSX props on SVG elements.

## Sound map

125 BPM (`0.48 s` per beat), stereo 48 kHz, normalized to `-14` LUFS (`-1` dBTP ceiling). Give each sound one job:

1. **Music bed:** Minimal dark electronic pulse (tight kick, 16th hi-hat, plucked minor sub-bass, subtle arpeggio) from `0.00` to `10.95 s`; drops to a faint glassy pad from `11.08` to `11.98 s` (silence before the reveal); finishes with one resonant bass chord tail at `12.00–12.95 s`.
2. **Dial ticks:** Crisp glassy micro-clicks on each stepped landing (`0.02`, `0.24`, `0.50`, `0.74 s`).
3. **X-ray whoosh bridges:** Filtered sweeping shimmer panning across all five X-ray windows (`0.78–1.88`, `3.45–4.08`, `5.20–6.06`, `8.90–9.26`, `10.50–11.08 s`).
4. **Beat impacts:** Tight sub-bass snap on every colour landing (`1.90`, `4.10`, `6.08`, `7.85`, `8.20`, `9.28`, `11.10`, `12.00 s`).
5. **UI & rocket cues:** Double message pop at `4.12 s`, ascending odometer micro-ticks at `6.22–6.72 s`, and a rising stereo thruster whoosh during the flight (`9.74–10.48 s`).

## Templates

Copy the seven templates into `work/` and edit only each file's `CONFIG` object. Leave `xray`, `xrayDim`, `characterColor`, `characterEnd`, and `trailCore` empty (`''`) so every shade derives cleanly from `CONFIG.accent`. Test every file with `plastic code check <file> --width <W> --height <H> --fps 60 --duration <D> --sheet <png>` at your target dimensions (`1920x1280`, `1920x1080`, or `1080x1920`) and inspect the sheet before applying to the timeline. When inspecting the assembled project with `plastic look --at`, pass mid-frame times `(frame + 0.5) / 60` so boundary timestamps never floor to the previous frame.

| Template | Inputs mapped into `CONFIG` |
|---|---|
| `token-dial.tsx` | `accent`, `character` (SVG paths), `tokens` (8 labels, colours, icons; use `'accent'`/`'accentDark'` for the brand token), optional `xray`/`xrayDim`/`characterColor` |
| `phone-orbit.tsx` | `accent`, `character` (SVG paths), `appIcon` (SVG paths), `tokens`, `chatText`, `characterStart`, optional `characterEnd` |
| `xray-chat.tsx` | `accent`, `character` (SVG paths), `userPrompt`, `replyLine1`, `replyPrefix`, `replyTokenLabel`, `replyTokenColor`, optional `xray`/`xrayDim`/`characterColor` |
| `xray-drop-screen.tsx` | `accent`, `character` (SVG paths), `statusTime`, `navTitle`, `navBadge`, `counterLabel`, `counterTarget`, `counterUnit`, `heroIcon`, `heroIconColor`, `heroTitle`, `heroSubtitle`, `heroLeftLabel/Value`, `heroRightLabel/Value`, `listHeading`, `steps`, `exitTokens` |
| `tilted-tokens-type.tsx` | `accent`, `prefix`, `replacedLetters`, `textColor`, `tokens` |
| `mascot-flythrough.tsx` | `accent`, `character` (SVG paths), `xrayWord`, `leftWord`, `rightWord`, `miniTokens`, optional `xray`/`trailCore`/`characterColor` |
| `tagline-wordmark.tsx` | `accent`, `taglinePrefix`, `taglinePlatform`, `wordmark`, optional `xray` |

## Checklist of common failures

- **Crossfading X-ray mode:** X-ray must hard-snap on and off, never fade gradually.
- **Wide accent haze graying blacks:** Keep `#000000` pure black; confine glow tightly to lines and active icons.
- **Thick pill bars for flight trails:** Keep flight trails thin, tapered to a point, flickering slightly, and fading out within `~1.5` character body lengths.
- **Flat, evenly sharp dial:** Keep the dial ring much larger than the frame, tilted in 3D, with aggressive DOF blur on every token and tick away from the active pointer.
- **Flat or clipped phone:** Extrude a brushed metal edge behind the glass, add a bright lit rim and one soft diagonal reflection, and keep the tilted phone (~80% width) fully inside the frame.
- **Small low-contrast app screen:** Fill ~94% of frame height when pulled back and keep UI secondary labels at `#B0B5C2`–`#C6CAD4` (`15–22 px`).
- **Hard dial-to-phone cut:** Let tokens break off the dial in the last 6 frames and arrive from the same direction across the first 8 frames of Scene 2.
- **CamelCase SVG props:** Always keep `strokeWidth`, `strokeDashoffset`, `strokeLinecap`, `textAnchor` inside `style={{}}`.
- **Wrong `plastic look --at` frame or 30 fps export:** Pass mid-frame times `(frame + 0.5) / 60` to `plastic look --at`, and always pass `--fps 60` when exporting (`plastic export ./launch.plastic final.mp4 --size 1920x1280 --fps 60 --bitrate 12 --target-lufs -14 --limiter-ceiling-dbtp -1`).

# Visual essay reel: house style

A short spoken thought, shown rather than explained. Default canvas is 1440×1080 (4:3) at 24 fps for a tactile film-frame feel, and every template also adapts cleanly to 1080×1920 (9:16). Read `plastic docs editing-principles` before you start, lock your five glue lines in `work/glue.md`, and check every scene against them.

The whole style lives in contrast: quiet lowercase type dead center on textured off-white paper, broken suddenly by near-black film stock, glowing thermal silhouettes, thick-outlined pixel-art objects, and one sharp flat brand accent (default `#e02712`, set via `CONFIG.accent`).

## Format

| Thing | Value |
|---|---|
| Default frame | 1440×1080 (4:3), 24 fps. Templates also work at 1080×1920 (9:16). Set canvas first with `plastic project canvas <project> --width <W> --height <H> --fps 24`. |
| Length | About 20 s for ~28–38 spoken words, or ~26–28 s for up to ~55 words. Follow actual voice lengths rather than a fixed frame count: 1 question, 1 flat answer + pivot, 3 single words, 1 lead-in line, and 1 resolving word (4 letters default). |
| Export | H.264, `plastic export <project> final.mp4 --size <width>x<height> --fps 24 --bitrate 12 --target-lufs -14 --limiter-ceiling-dbtp -1.5` (`1440x1080` or `1080x1920`), stereo, about `-14 LUFS`, leaving ~1.5 dB true-peak headroom. |

## Pictures: stock only

- **Real stock video and code graphics only — never AI-generated images or video.**
- **Side-profile person (scene 2):** search Pexels video with `plastic stock "man side profile studio portrait" --video --sheet profile.png` (pick a clean left-facing or flippable head-and-shoulders profile against a plain studio backdrop).
- **Rising open hand (scene 6):** search Pexels video with `plastic stock "single hand raised fingers open studio" --video --sheet hand.png` (pick a single vertical hand rising from the bottom edge with fingers spread).
- Bind both videos with `matte: true` (CLI: `plastic graphic <project> work/thermal-subject.tsx --at <t> --duration <d> --asset subject=<media-id>,loop,matte`) so Apple Vision cuts them onto transparency and the SVG `<feComponentTransfer>` gradient map turns real skin lighting into thermal purple → crimson → orange → white-hot silhouettes.
- Keep all Pexels credit lines in `work/credits.txt`.

## Type and colour

| Role | Font & size | Colour |
|---|---|---|
| Opening hero word | `Inter Tight` 700, `-0.06em` tracking, ~24% of short side | Sepia ink `#2b1e16` on paper `#dad7db` |
| Quiet body lines & split text | `Inter Tight` 700, `-0.055em` tracking, ~3.9% of short side (4:3) / ~6.5% (9:16 phone) | `#2b1e16` on paper; `#fff6eb` with soft warm glow on dark `#151216` |
| Keyword accent cards | `Inter Tight` 700, `-0.055em` tracking, ~6.0% of short side | `#fff6eb` beside a white caret block (`█` → `|`) |
| Final resolving word | `Inter Tight` 700–800, uppercase, ~4.0% of short side | `#1a1514` on paper, `#fff6eb` on dark, `CONFIG.accentText` on `CONFIG.accent` |

Install before rendering: `plastic fonts install "Inter Tight" --styles 500,600,700,800`.

### Palette

- **Paper surface:** `#dad7db` center fading through a soft vignette to `#bcb6bc`. Never pure `#ffffff`.
- **Dark film stock:** `#151216` with tiny faint dust specks. Never pure `#000000`.
- **Construction dashes:** `#7d6356` (warm muted umber).
- **Single flat accent (`CONFIG.accent`):** default `#e02712` (1-frame flash, keyword accent shapes, halo & surface beat, closing pen scribbles; `CONFIG.flashGold` default `#d6a318` for the 1-frame gold flash).
- **Four-pointed light star (`CONFIG.starAccent` & `CONFIG.starGlow`):** default deep blue `#125a9c` with bright cyan edge `#42f0ff`, collapsing into `CONFIG.accent` before fading cleanly to dark `#151216`.
- **Thermal silhouette ramp:** `#151216` (black) → `#5c116a` (purple) → `#d92027` (crimson) → `#f58216` (orange) → `#fffbe0` (white-hot). Built from real Pexels video with `matte: true` and an SVG `<feComponentTransfer>` gradient map.

## Scene grammar (fractions of length D)

Keep ONE code graphic active per frame on the main video track. Cut cleanly on exact `frame / 24` boundaries (full precision or via `plastic source apply`).

| # | Scene | From | To | What | Template | Editing principles used |
|---|---|---|---|---|---|---|
| 1 | Opening question | 0.000 | 0.192 | Hand-drawn scribble + 1f accent/gold flashes → giant word between dashed construction lines → 5-frame pixel-block smear → small dead-center question word by word → cursive pen scribble + oval circle on stressed word → 1f accent burst → razor 4-pointed star (`starAccent`/`starGlow`) sweeps from left turning day to night, fading cleanly to dark. | `opening-question.tsx` | Land on the beat, Lead the eye with one color, Hold the big word for a beat |
| 2 | Thermal person | 0.192 | 0.323 | Side-profile real person (`matte: true`, thermal gradient) warms on the right while the flat answer lands left; pivot builds word by word as night returns to day and profile cools to ink, ending in a fast burn wipe. | `thermal-subject.tsx` (`mode: 'profile'`) | Match the shape across the cut, Slow down to read / speed up to travel, Hold the big word for a beat |
| 3 | Pixel ring orbit | 0.323 | 0.409 | Tilted 3D perspective ring of 12 thick-outlined pixel objects turning smoothly on paper with pulsing dark ink smudges inside. | `pixel-ring.tsx` (`mode: 'orbit'`) | Pull back for scale, Keep one beat across uneven cuts |
| 4a | Keyword 1 | 0.409 | 0.450 | Near-black film card: 1 pixel object with 1 flat accent 4-pointed star glint + lowercase word with shrinking white caret. | `keyword-card.tsx` (`accentShape: 'star'`) | Land on the beat, Lead the eye with one color, Start the voice before the face |
| 4b | Ring carousel 1 | 0.450 | 0.489 | Close-up horizontal pass of the pixel ring on paper with thin accent speed dashes. | `pixel-ring.tsx` (`mode: 'carousel'`) | Slow down to read / speed up to travel, Keep one beat across uneven cuts, Move the sound with the object |
| 4c | Keyword 2 | 0.489 | 0.519 | Near-black card: 1 pixel object with sweeping flat accent diagonal ribbon + second keyword + caret. | `keyword-card.tsx` (`accentShape: 'ribbon'`) | Land on the beat, Match the shape across the cut, Lead the eye with one color |
| 4d | Ring carousel 2 | 0.519 | 0.544 | Second fast close-up pass of the pixel ring ending in a brief motion smear. | `pixel-ring.tsx` (`mode: 'carousel'`) | Slow down to read / speed up to travel, Keep one beat across uneven cuts |
| 4e | Keyword 3 | 0.544 | 0.587 | Near-black card: pixel object (optional `spin: true`) with popping flat accent sparks & curls + third keyword + caret. | `keyword-card.tsx` (`accentShape: 'sparks'`) | Land on the beat, Lead the eye with one color, Move the sound with the object |
| 5 | Ring to ink dots | 0.587 | 0.679 | Upright circular ring spins fast with ink trail, bursts outward, and objects pop one by one into ragged dark ink dots with whipping arcs, pulling into a dark swirl. | `pixel-ring.tsx` (`mode: 'dissolve'`) | Cut long tasks to their key steps, Change the shape / keep the material |
| 6 | Thermal hand | 0.679 | 0.781 | Real rising open hand (`matte: true`, thermal gradient) at bottom center with fingertip sparks; lead-in line splits left and right along the center midline. | `thermal-subject.tsx` (`mode: 'hand'`) | Push in on the key words, Match the shape across the cut, Drop the sound before the reveal |
| 7 | Final word objects | 0.781 | 0.847 | Resolving word spelled across 4 rapid beats (6–10 frames each), one pixel object centered per beat, cycling paper / black / accent / black with growing radial halos. | `letter-objects.tsx` | Land on the beat, Match the shape across the cut, Change the shape / keep the material, Lead the eye with one color |
| 8 | Closing scatter | 0.847 | 1.000 | Fast ink-whip burst → letters scatter to the edges with tiny ink specks → thin dancing accent pen scribbles circle each letter → sudden center ink+accent scribble tangle echoing frame 0. | `scatter-outro.tsx` | Change the shape / keep the material, Drop the sound before the reveal, Frame the offer with the first shot, Hold the big word for a beat |

## Motion rules

- **Word arrivals:** every spoken word lands on its exact ElevenLabs alignment timestamp with a 2–3 frame (`0.08–0.12 s`) horizontal pixel-block smear (`scaleX` 1.25 → 1.0 + brief blur + 2-frame ink bar). Never fade words slowly.
- **Easing:** ease-out cubic (`1 - (1 - t)^3`) or quintic for entrances and stops; ease-in-out cubic for day/night color turns and slow drifts. Never linear for entrances.
- **Perspective ring:** depth scale runs `0.56` (back) to `1.28` (front), depth-sorted every frame so front sprites cleanly overlap back sprites.
- **Hand-drawn cadence:** closing accent pen scribbles step every 2 frames (`12 fps` on a `24 fps` timeline) so they feel hand-animated over smooth drifting letters.
- **Thermal life:** both silhouettes come from real Pexels video with `matte: true`, never static cut-out stills. Warm in from purple to glowing orange over `0.32 s`.
- **Single graphic per frame:** bake paper vignette and dark film dust inside each scene graphic so no second overlay graphic stacks on top.

## Pixel-art objects in code

`opening-question.tsx`, `pixel-ring.tsx`, `keyword-card.tsx`, and `letter-objects.tsx` all store their sprites inside `CONFIG.sprites` in a simple palette-and-grid map (`pal` + `rows`, where `.` is transparent and `K` is a 1-pixel `#111016` thick contour). For a new topic, edit `CONFIG.sprites` (or pass inline `{ pal, rows }` sprite objects) while keeping the 1-pixel dark outline and 3–5 color shading.

## Sound map

- **Voice:** warm, young, close, unhurried ElevenLabs voice (`plastic voice <project> "<phrase>" --engine elevenlabs --voice <id> --speed 0.96 --stability 0.45`), one call per phrase (8 phrases total). Generate at spaced placeholder times first (or measure each phrase's duration), read word onsets from `transcript.json` / `plastic audio transcribe`, compute exact `frame/24` scene cuts, and place audio cleanly via `plastic source apply`. Use `voice-4` as a subtle J-cut leading into Keyword 1.
- **Music bed:** use `plastic music <project> calm` first (fast and reliable); if you want CC stock audio instead, try `plastic stock "minimal ambient synth" --audio --category music` (note that anonymous Openverse audio queries frequently return HTTP 429). Duck under speech (`plastic audio duck <project> --music <id> --amount -11`) and **drop the music completely for `0.4 s` before the final resolving word**, bringing a soft quiet tail back for the closing scatter.
- **Effects (4 jobs max):** soft `click` on the opening flashes & keyword carets, subtle `whoosh` on the star sweep and burn wipe, quiet `pop` as ring objects dissolve into ink dots, soft `hit` (`--duration 0.25` so rapid beats never overlap) on the final-word beats (`plastic sfx`).
- **Loudness:** measure with `plastic audio loudness <project>`; keep ~1.5 dB true-peak headroom before export limiting and deliver at `-14 LUFS`, `-1.5 dBTP`.

## Templates & CONFIG keys to set

Copy each template into `work/`, edit only `CONFIG`, test at `1440x1080` and/or `1080x1920` with `plastic code check <file> --width <W> --height <H> --fps 24 --duration <D> --sheet <png>` (omit `--frames`, which must be at least 6, or pass `--at` for exact timestamps), and place with exact `frame / 24` cut boundaries. When inspecting rendered frames with `plastic look --at`, always pass mid-frame times `(frame + 0.5) / 24` so timestamps never floor down to the previous frame.

| Template | Scenes | Required `CONFIG` keys | Assets |
|---|---|---|---|
| `opening-question.tsx` | 1 (Opening question) | `accent`, `flashGold`, `starAccent`, `starGlow`, `heroWord`, `heroNext`, `words` (`circle`, `spotlight`), `floatSprites`, `sprites`, beat timestamps | none |
| `thermal-subject.tsx` | 2 (Person), 6 (Hand) | `mode: 'profile' \| 'hand'`, `phrase1`, `pivotAt`, `phrase2`, `leftWords`, `rightWords`, `flipX`, `subjectScale` | `subject` (`--asset subject=<id>,loop,matte`) |
| `pixel-ring.tsx` | 3 (Orbit), 4b/4d (Carousels), 5 (Dissolve) | `mode: 'orbit' \| 'carousel' \| 'dissolve'`, `accent`, `order`, `sprites` | none |
| `keyword-card.tsx` | 4a, 4c, 4e (Key words) | `word`, `wordAt`, `sprite`, `sprites`, `accent`, `accentShape: 'star' \| 'ribbon' \| 'sparks'`, `spin`, `tiltEnd` | none |
| `letter-objects.tsx` | 7 (Final word) | `word`, `accent`, `accentText`, `beats` (with `bg`, `halo`, `sprite`, `spin`), `sprites` | none |
| `scatter-outro.tsx` | 8 (Closing scatter) | `word` (matches scene 7), `accent`, `whipEnd`, `scribbleStart`, `collapseStart`, `duration` | none |

Every template draws a clean stand-in when `subject` is omitted so offline `code check` sheets render cleanly; always supply real Pexels video with `matte: true` in the project.

## Common failures checklist

- **Wrong project canvas fps:** run `plastic project canvas <project> --width <W> --height <H> --fps 24` before placing scenes so `frame / 24` boundaries align without gap warnings.
- **Rounding gaps on `plastic graphic`:** pass full-precision `frame / 24` times or assemble edge-to-edge in `timeline.tsx` with `plastic source apply`, and pass `--duration 0.25` on rapid `plastic sfx hit` calls.
- **SVG attribute bugs:** always put `strokeWidth`, `strokeLinecap`, `strokeLinejoin`, `strokeDasharray`, and `textAnchor` inside `style={{}}` so Plastic/React renders them cleanly.
- **Stacked code graphics:** keep one `<code>` item per frame; never stack a separate grain graphic over every scene.
- **Flat pure white or pure black:** paper must stay warm off-white (`#dad7db`) with a vignette; night must stay textured near-black (`#151216`).
- **Thermal looks like a flat tint:** use an SVG `<feColorMatrix>` + `<feComponentTransfer>` table LUT with 5 stops (black → purple → red → orange → white-hot) so real skin highlights glow yellow-white while shadows stay deep purple/red.
- **Still thermal subjects:** use real Pexels video with `matte: true`, never a frozen photo.
- **Wrong aspect clipping:** test every template at both `1440x1080` and `1080x1920` with `plastic code check --sheet` before placing.
- **Frame-boundary flooring on `plastic look`:** pass mid-frame times `(frame + 0.5) / 24` to `plastic look --at`.
- **Late word arrivals:** read exact millisecond timestamps from `transcript.json` and snap every word onset to its spoken start.
- **Loudness clipping:** leave at least 1.5 dB of true-peak headroom before the export limiter (`--target-lufs -14 --limiter-ceiling-dbtp -1.5`).

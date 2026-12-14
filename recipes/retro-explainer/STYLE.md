# Retro history explainer: house style

A 9:16 narrated motion-graphics explainer about one historical person or discovery, in the style of a retro Instagram
reel about Ignaz Semmelweis (40.9 s, rebuilt in Plastic over three judged rounds). Twelve scenes, one per voiceover
sentence. Every scene is a staged collage: real stock photos and video on paper, wood, linen and graph paper, heavy
display type, a camera that never stops moving, and a fine halftone screen over everything. Crimson means danger, green
means the fix.

## Format

| Thing | Value |
|---|---|
| Frame | 1080x1920, 30 fps. Design units = px of a 1080x1920 frame. |
| Length | About 40 s: a ~100-word, 12-sentence script at about 2.5-2.7 spoken words per second. |
| Export | H.264, `--bitrate 12`, stereo, about -14 LUFS. Frame count = length x 30, exactly. |

## Pictures: stock only

- **Real stock photos and stock video only, never AI-generated images or video**, and never edit a generated image.
  A real photo graded toward the look always beats a generated render.
- **Video for every moving subject**: a person walking, hands washing, an ambulance driving, cells drifting.
  `plastic stock "<subject action angle>" --video --aspect tall` (Pexels; also try without `--aspect` and with
  `--aspect wide`). Try three or more phrasings for the main subject before you settle.
- Photos for still props and backdrops: `plastic stock "<thing material angle>" --aspect tall`. Pick by silhouette,
  angle and colour, not by topic. Period subjects: "victorian man portrait", "antique photograph women", "old man black
  coat", "priest cassock".
- Cut people out of video with `matte: true` on the code asset (`assets: {walker: {src: "clip", matte: true}}`, or
  `--asset walker=clip.mp4,matte` in `code check`). Cut stills out with `plastic media cutout <project> <media>`.
- Grade every stock layer inside the graphic with a CSS `filter` toward the scene: warm sepia for the past, cool teal
  for the operating room, saturated cyan sky and sunny grass for the title.
- Keep credits in `work/credits.txt`.

## Type and colour

| Role | Font | Colour |
|---|---|---|
| Display words, titles | Rammetto One (heavy display) | ink `#2b303b`, danger `#e3262b` |
| Era, the moral, single spotlit words | Playfair Display italic 700-900 | `#151515`-`#262626` |
| "The result" typewriter lines | Courier Prime 400 (light, not bold) | `#dcdcdc`, result green `#38e84a` |
| Newspaper, chart labels, name card | Old Standard TT 400/700 | `#1a1712`, chalk `#e9e6dd`, name `#e0262b` |

Install them before rendering, so Chromium does not fall back to system fonts:
`plastic fonts install "Rammetto One"`, `plastic fonts install "Playfair Display"`,
`plastic fonts install "Courier Prime"`, `plastic fonts install "Old Standard TT"`.

Crimson `#d4161d`-`#e3262b` for danger (deaths, the rejected idea, the red curve). Green `#22a42c`-`#3dff52` for the
fix (the falling death rate). Highlighter `#f6b71c`. Backdrops: crimson linen `#9a2020`, walnut, warm graph paper.

## Scene grammar (fractions of the reel length D)

`structure.json` has the same scenes with their events. One scene per sentence: cut on the first word of the next
sentence, and put every word reveal on its voice onset. Times below are fractions of D (the source D = 40.87 s).

| # | Scene | From | To | What | Template |
|---|---|---|---|---|---|
| 1 | Hook | 0 | 0.078 | The shock claim. A night photo of the building, tilted +25 deg and rolling level by 0.021 D; a vehicle crosses; a fast push-in through a red-lit window with radial blur into a bright, cool-teal stock video of the scene. | (stock + `iris-wipe.tsx` style mask) |
| 2 | Title | 0.078 | 0.183 | Sky iris from the top edge with a white bloom ring, a portrait card on red, then the kinetic sliding title over sky and field. | `iris-wipe.tsx`, `kinetic-title.tsx` |
| 3 | Name card | 0.183 | 0.245 | Spin iris into a period room; camera rolls level onto a three-quarter-length portrait; torn-paper banner with the name; zoom-blur pull-out. | `iris-wipe.tsx`, `name-card.tsx` |
| 4 | The problem | 0.245 | 0.378 | Graph-paper desk: the era in italic serif, an old photo dropped and taped, a chalkboard chart slides in, punch-in, the red line draws the rise. | `chart-desk.tsx` |
| 5 | The insight | 0.378 | 0.502 | Parallax corridor walk between labelled doors: a full-body walker (stock video, `matte: true`, one scale, floor shadow) leaves one door and walks in profile into the other. Racks out of focus before the cut. | (stock video + code) |
| 6 | The fix | 0.502 | 0.563 | Overhead, symmetrical shot of the action (hands washing at a round white basin), full bleed, stock video. | (stock video) |
| 7 | The result | 0.563 | 0.614 | Circle iris into a dark chart: a green line falls, the emerald fill rises, a typewriter "the result" line in two colours, a rotational whip-snap. | `typewriter-chart.tsx` |
| 8 | The pushback | 0.614 | 0.664 | White-glow iris onto walnut; a clipboard sweeps in and the title lands word by word; vertical whip-pan up. | `iris-wipe.tsx` (glow), `word-reveal-card.tsx` |
| 9 | The proof | 0.664 | 0.754 | Whip-pan lands on a newspaper on crimson linen beside photographic props; highlighter sweeps the headline. | `newspaper.tsx` |
| 10 | The cause | 0.754 | 0.795 | Microscope iris: a feathered eyepiece circle sweeps in from the top right over moving red cells (stock video graded crimson), then racks out. | `iris-wipe.tsx` (soft edge, no ring) |
| 11 | The moral | 0.795 | 0.869 | Spotlit italic serif words one at a time on graph paper, a rising open hand, rack focus, hard cut. | `spotlight-words.tsx` |
| 12 | Hook echo | 0.869 | 1.0 | The hook again, as three justified Rammetto lines landing word by word on woven linen; the lower lines collapse upward and the block whips off the top with blur. End on the last word, no outro card. | (copy the reveal and exit from `word-reveal-card.tsx`) |

Over the whole reel, on the top track: `halftone-overlay.tsx` (fine dots and a soft vignette).

### Transitions

- **Circle and iris wipes** with a crisp edge (5 px) and a white bloom ring. Spin the incoming picture with `spin` when the reference turns.
- **Whip-pans** with real directional blur: `MotionBlur` from `plastic/motion`, 24-32 samples, frame-sized layers.
- **Rack focus** before many cuts: a `filter: blur()` ramp of 0 to 9-14 px over the last 0.17-0.25 s of the scene. This is a focus pull, so plain blur is right here; motion is not.
- **Hard cuts** everywhere else. No crossfades.

### Motion rules

- The camera always moves: slow push or pan, roll, or drift. Nothing holds still for more than about 0.3 s.
- `MotionBlur` on every fast move (whips, drops, sweeps, word reveals that move); keep slow moves sharp.
- Words land on their voice onsets with a 0.12-0.3 s fade from a 6-10 px blur.
- Hide a scene's layers once it ends, so nothing shows through the next transition.

## Voice, music and sound

- Voice: `plastic voice <project> "<sentence>" --engine elevenlabs --at <seconds>`, one call per sentence, placed back
  to back with gaps under 0.25 s. A warm, clear documentary narrator. Transcribe with `plastic transcribe <project>`
  and read each word's time (or `plastic search <project> "<phrase>"`) before you place reveals.
- Music: `plastic stock "<retro, playful, documentary> instrumental" --audio --category music`, about 18-22 dB under
  the voice (`plastic audio duck <project> --music <music track>`), running to the last frame with a 0.3 s fade.
- Sound: a whoosh on each whip-pan and iris (`plastic sfx <project> whoosh --at <s>`), a typewriter click bed under the
  typed line, a soft hit on the name card.
- Check `plastic audio loudness <project>`: about -14 LUFS.

## Templates

Copy a template into the project's `work/` folder, edit only the `CONFIG` object at the top, and add it with
`plastic graphic <project> work/<file> --at <s> --duration <s> --asset name=<media>[,matte]`. Template times are
seconds from the start of that clip. Run `plastic code check <file> --width 1080 --height 1920 --sheet <png>` (with
`--duration` set to the clip length and an `--asset` for each picture) on every edit, and look at the sheet.

| Template | Scene | Assets |
|---|---|---|
| `kinetic-title.tsx` | sliding display words over sky and field, row MotionBlur, per-word blur-in | `sky`, `field` |
| `iris-wipe.tsx` | circle wipe with bloom ring, optional spin, white glow or soft eyepiece | `incoming` |
| `name-card.tsx` | camera roll onto a portrait, torn-paper name banner, zoom-blur pull-out | `room`, `portrait` (matte), `desk` |
| `chart-desk.tsx` | graph-paper desk, era heading, taped photo, chalkboard chart, drawing red line, camera keys | `photo` |
| `typewriter-chart.tsx` | dark chart, green line and emerald fill, two typed lines, rotational whip-snap | `grunge` |
| `word-reveal-card.tsx` | clipboard on walnut, word-by-word title, entry sweep and whip-pan exit with MotionBlur | `wood`, `clip` |
| `newspaper.tsx` | whip-pan onto a newspaper on crimson linen, line-by-line highlighter, props | `cloth`, `photo`, `prop1`, `prop2` |
| `spotlight-words.tsx` | one italic serif word at a time, triangular spotlight, window shadows, rising hand, rack focus | `hand` (matte) |
| `halftone-overlay.tsx` | fine halftone dot screen and vignette over the whole reel | none |

Every template draws a stand-in when an asset is missing, so check sheets render without assets; give the real
stock in the project. Keep each `MotionBlur` child at most frame size.

## Known traps (from the judges)

- **AI-generated pictures.** Rejected outright, even as a base for edits. Stock only.
- **Stills where the reference moves.** A frozen cut-out gliding sideways reads as a slideshow. The walker needs a real
  walk cycle at one fixed, full-body scale with a floor shadow; hands need to rub; cells need to drift.
- **No motion blur, or fake blur.** Every whip, drop and sweep needs `MotionBlur`; `filter: blur()` is only for focus pulls.
- **Late reveals.** Words 3-6 frames late were the most common timing fault. Lock every word to the voice onset and
  check consecutive frames around each one.
- **Coarse or heavy texture.** Coarse dark halftone dots muddy skies and walls; repeating "zebra" shadow bars and tiled
  graph-paper seams look fake. Keep the dots fine and faint and draw the paper.
- **Wrong period or wrong person.** Modern faces, masks, a tuxedo with a phone, a T-shirt for a doctor, a child's hand.
  Pick by costume and era.
- **Flat vector stand-ins** for a building, a desk, a clipboard or a thermometer. Use photographs.
- **Letterboxing and cropping.** A black band under a cropped clip, a subject cropped at the thighs, a prop pushed off
  the frame. Frame full bleed and keep each prop whole.
- **Feathered irises and grey surrounds.** Iris edges stay crisp; white surrounds stay pure white.
- **Wrong direction.** The opening tilt starts clockwise; spin irises turn counter-clockwise; whip-pans are vertical.
  Check each direction against the plan before you tune timing.
- **Overlapping exits.** When lines collapse, fade the lower lines as they slide up; never pile opaque lines on top of
  each other.
- **Muddy grades.** A green cast on skin, a blown-out sink, a dark muddy operating room. Grade each clip toward the
  scene and look at it at full size.
- **Repeated body text.** Write distinct text for each newspaper column and never truncate a headline.
- **Exporting at the default bitrate.** Use `--bitrate 12`.

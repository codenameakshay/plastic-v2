# Creator tutorial reel: house style

A 9:16 talking-head tutorial reel in the style of an Instagram creator reel, "how I made this AI video in 3 steps" (72.8 s).
The whole picture sits in a rounded, vignetted landscape "old TV / CRT" window centred on a black canvas. A host talks to camera in a warm
room. A hook (a claim, then "for example...") leads into a fast surreal B-roll montage that proves it, then "here's how I made it" and
numbered steps. App screens are rebuilt as motion graphics. Big condensed kinetic titles strobe, blur in and flash. A promo or offer
section ends on a "comment WORD" call to action. Fast, loud, playful. `structure.json` has every number below as data.

The numbers come from a 5-round rebuild of the reference, judged frame by frame. They are measured, not guessed. Keep them.

**Read this file at the start of every round and again after any long break.** A fresh chat session forgets the rules; restate the
hard rules (stock footage only, every shot must move, no AI image generation unless asked, the user's own voice) in every brief.

## Format

| Thing | Value |
|---|---|
| Canvas | 1080x1920, 24 fps. `plastic project canvas <project> --width 1080 --height 1920 --fps 24`. Design units = px of a 1080-wide frame. |
| Length | The length of the creator's own voice track. The reference is 72.833 s = 1748 frames. Frame numbers below are f = seconds x 24. |
| Canvas outside the window | Pure black `#000000`. Never show black *inside* the window (not for a walk-out, not for a slide). |
| Export | `plastic export <project> out.mp4 --size 1080x1920 --fps 24 --bitrate 12`, audio untouched (see Audio). |

## Beat structure (fractions of the length D)

The reference's seconds are an example. Scale each beat to the creator's script and cut on voice onsets.

| Beat | From | To | Reference s | What |
|---|---|---|---|---|
| Hook | 0 | 0.138 | 0-10.0 | Host close-up, captions word by word. "idk if you've noticed..." A cut to a yellow room at 4.5-5.5 s. Opening words sit *behind* the host. A "lv. 0 -> 99" counter with a background flash every 3 frames. A jump-cut zoom out at 8.96 s. |
| Proof montage | 0.138 | 0.252 | 10.0-18.3 | The surreal B-roll that proves the claim. A TV push-in, an "ALL OF THIS?" title, a stomp and a camera tilt, then a title that builds: "WAS MADE IN 3 STEPS". A 1-frame strobe cut back to the host (f435-439). |
| Intro | 0.252 | 0.335 | 18.3-24.4 | "here's how i made this video using" (centred, yellow-green highlight steps across the words). A strobe title ("THE NEW 4K"), a model name that blurs in, a big wordmark splash, "first, we're gonna need two things". |
| Step 1 | 0.335 | 0.503 | 24.4-36.7 | Assets. A character-sheet PiP and a location PiP. A good / sloppy PiP pair. App screen 1: the prompt types, the model pill, GENERATE. The title badge at f844. A push into GENERATE at f864-880. |
| Step 2 | 0.503 | 0.650 | 36.7-47.4 | The location. A fan of three tilted cards behind the italic script "location.". A "liminal space" collage. App screen 2 (sky and checker floor). |
| Step 3 | 0.650 | 0.789 | 47.4-57.5 | "all of our assets" (blur in), the model title, "IN 4K" strobe. App screen 3 over the host at about 85% opacity, a model dropdown. |
| Payoff | 0.789 | 0.858 | 57.5-62.5 | "AND THAT'S IT." in front of the host, a walk-out gag over an empty room ("we're done here."), "seriously.", "that's all it takes." with the highlight sweeping word by word. |
| Promo | 0.858 | 0.972 | 62.5-70.8 | "RIGHT NOW" strobe, a big centred wordmark that holds through "60% off", "14 days", "60 days", then "for limited time only". |
| CTA | 0.972 | 1.0 | 70.8-72.8 | A sharp host shot. `comment "WORD" and i'll send you the link :)`, the keyword in lime. End the caption on the last-but-one frame so the loop frame is clean. |

Fit your own script into these beats. If the tutorial has 2 steps or 5, keep the shape: hook, proof, "here's how", numbered steps with
an app screen each, payoff, optional promo, CTA.

## The TV frame (`templates/tv-frame.glsl`)

- A `<shader>` on the topmost video track over the whole length. It crops everything below it, captions and titles included.
  Place it with `shaderComposition={{ template: "recipe/templates/tv-frame.glsl", amount: 1, region: "all" }}` (path relative to the
  timeline TSX file) or paste the GLSL into `source`. See `plastic docs shader`. Tracks above the shader draw uncropped; keep only a deliberate full-canvas flash there.
- Window box on a 1080x1920 frame: left x=23, right x=1057, top y=665, bottom y=1255. That is 1034x590, about 16:9, 95.9% of the width,
  centred (the 4:3 guess from the first round was wrong). Type and cards use a window 2 px inside it: x 24, y 667, w 1032, h 586.
- **Corner profile: a squircle, not a rounded rectangle.** The top edge curves gently into the corner. First lit x at rows 1 / 5 / 10 / 20 / 40 / 60 / 90 / 120
  below the top edge is **315 / 145 / 106 / 76 / 50 / 38 / 30 / 26** (left edge x=23, top y=665). A rounded rectangle of radius 117 gives 125 at
  row 1 and fails. The first squircle fit gave 317 / 237 / 195 / 147 / 105 / 73 / 48 / 37, about twice too round: it overshot.
  The shipped shader measures 314 / 144 / 106 / 76 / 50 / 38 / 30 / 26.
- **Vignette:** a soft, dark, wide perimeter. On a white frame the top edge reads about 51 / 90 / 126 at 1 / 2 / 4 % of the window height inward.
  The shader gives 52 / 77 / 126 at 6 / 12 / 24 px. A tight 14 px ramp was far too sharp. Feather the cut by about 1 px. No RGB channel split on text or UI (it fringes crisp type).
- Verify with `plastic media measure <project> <white-frame-png> --box 0,<665+row>,1080,1 --threshold 24`, or MCP `measure_frame`, on a bright frame (the
  sky or a white graph-paper screen), one call per row. Agree within about 5 px. Do this once after placing the shader and once before export.

## Captions (`templates/captions.tsx`)

- Helvetica Neue Bold 700 (Inter fallback), white, shadow `0 2px 7px rgba(0,0,0,.65), 0 0 2px rgba(0,0,0,.5)`. No plate, no stroke, no glow. Letter-spacing -0.4 px.
- Size 44-54 px of a 1080-wide frame for body lines (50 normal, 44-48 under an app screen), 34-36 for the CTA line, 118 for a one-word punch
  ("seriously." was 162 px at about 64% of the window width).
- Colours: white; lime `#dcf55e` for keywords; pastel yellow-green `#e2f06a` for the *newest* word of a building line; red `#ff4a3c` for a negative word
  ("sloppy"), brighter than the first dark crimson try; yellow `#eee63c` for captions over the dark app screen.
- Position: x centred, y 0.735 of the window height (low), 0.835 under an app screen, 0.72 on the checker screen, 0.45 for the centred "here's how i made this video".
  The first caption of the opening sits at x 0.26, y 0.49, one word at a time.
- **Group by the voice:** 1-7 words, up to ~1.2 s per line, a new line on each phrase. In the opening: one word per caption, each word on until the next starts.
  Hard cut on and off; only a centred opener uses a 0.17 s cross-fade.
- Highlight rule: the one or two content words of a phrase ("GOOD", "character", "prompt", "assets") in lime. Negative word red. Not every word, not function words.
- **Timing: lock each start to the voice onset** (the transcript word time, `plastic transcribe`). The judges found captions 2-9 frames early or late
  in every round; the fix was always "move to the transcript time", never "feels right".
- A line that builds ("here's how i made this video"): words appear on their times, the newest from the 3rd on is `#e2f06a`, then the next phrase starts clean at its own frame.

## Kinetic type (`templates/kinetic.tsx`)

- **Fonts:** Anton (the main condensed display face), Stint Ultra Condensed (the 600+ px promo words: "all of our assets", "RIGHT NOW", "60% off"), a condensed
  calligraphic italic serif for script lines ("character sheet,", "a location."; Playfair Display Italic stands in), Helvetica Neue Bold for "seriously.".
  Install the fonts before the first render: `plastic fonts install "Anton"`, `"Stint Ultra Condensed"`, `"Playfair Display"`, `"Archivo Black"`.
- **Proportion:** stretch each title to a set fraction of the window width (`textLength`) and keep size within the ranges below. Titles 15-35% too tall and crowding the
  frame edge were marked down twice. Check each title at its middle frame with `look --against`.
  Typical: "ALL OF THIS?" 176 px at 44% wide; "WAS MADE IN 3 STEPS" 290 px at 80%; "THE NEW 4K" 308 px at 97%; model name 127-237 px at 32-65%;
  "IN 4K" 500 px at 82%; "AND THAT'S IT." 454 px at 95%, in the window with about 12% top and bottom margin; "that's all it takes." 446 px at 96%;
  "RIGHT NOW" 600 px at 96%; "60% off", "14 days", "60 days" 660 px at 57-59%; "for limited time only" 430 px at 93% (about 55% of the window height, not 70%).
- **Strobe:** on key titles the fill alternates every frame between warm cream `#f5f1c6` and **soft pastel pink `#e8a0e8`** (12 Hz at 24 fps). Not neon magenta, not one flat colour.
  Used on "THE NEW 4K", "IN 4K", "RIGHT NOW".
- **Blur-in:** "model name", "all of our assets", "60% off" and the wordmark blur in (and out) over about 3 frames. A horizontal directional smear on the model title's entry and exit. They never hard-cut.
- **Echo flashes and stutters:** a one-frame ghost at 112% / 50% opacity after a title ("ALL OF THIS?" f327, "WAS MADE IN 3 STEPS" f436 and f438, "AND THAT'S IT." f1409); a 4-frame on/off stutter on
  the first word ("are", f159-162); a 1-frame dark blink inside "AND THAT'S IT." (f1408).
- **Word pops:** every first draw pops from 105% over 0.1 s. "AND THAT'S IT." pops "AND", "THAT'S", "IT." at f1380 / 1383 / 1391.
- **Counter:** "lv. 0 -> 99": the number counts on a fast cubic ease-in from f190, hits 99 on f204, holds to f213; the background flashes on f192 / 195 / 198 / 201 / 204 (4-5 contrasting shots, one a red graffiti wall); a jump-cut zoom-out on f215.
- **Layer order, the biggest regression of round 2:**
  - **Behind the host** (type on a track under the host cutout): only the big words in the opening ("are", lime "now", white "on", red "another").
  - **In front of the host:** everything else, including "AND THAT'S IT." (it was wrongly put behind once), the PiP cards, the location PiP, "seriously.".
  - **Under a card collage:** the script "location." (drawn under the three tilted cards).
  - Use cutouts only where type sits behind the host. Never leave a full-length cutout track.

## App screens (`templates/app-screen.tsx`)

- Rebuilt as motion graphics, never recorded. A dark rounded card (1400x820 design px at 65% of the frame width) holding: a big grey headline, an Image / Video side tab,
  a prompt box with 3 thumbnails, placeholder text that turns into typing text with a blinking caret, a model pill (lime bars icon, name, chevron), 3-4 option chips,
  and a lime `GENERATE` button with a cost line, plus a pointer cursor (an I-beam while it types, a squash on the click).
- Background: graph paper with a light grey bezel (screen 1), blue sky with white clouds over a crisp black and white perspective checker floor (screen 2), or the host
  showing through the card (screen 3, card about 85% opaque, dropdown about 90%; 50% muddied the text and was marked down).
- Cross-fade in over about 9 frames (0.3 s); do not dip through black.
- **Zoom cap: 1.7x the resting framing.** GENERATE stays framed inside the dark card with the graph-paper border still visible. A 5-6x push that filled the frame with the button was marked
  down in round 4, after a 14-frame freeze before it. Start panning on f862 and ease continuously to f880; cut to the host on f880.
- Keep it alive: slow cloud drift, a moving cursor. A frozen app screen for 50 frames was marked down.
- The title badge ("PRODUCT 5.5"): two stacked words about 45% of the frame width, the number overlapping the baseline, a soft glow, a light fade in. Put the user's product in `badges`, `headline`, `model`, `button`.
- The inline badge on the checker screen sits to the right of "threw it in" and must not collide with the caption. Hold it to f1103; the next caption starts at f1104.

## PiP cards and the fan (`templates/pip-cards.tsx`)

- Character-sheet card: four poses of **one person in one outfit**. A sheet mixing different people was marked down.
- Location card: **right of the host's face**, x 56-95% of the window. Put it dead-centre and it covers her eyes (marked down). The sheet goes left (x 5-37%).
- Good / sloppy pair: two large cards side by side, centred, **in front of the host**, fully visible, with **sharp square corners**; the "sloppy" word in bright red. Clear them on the same frame.
- Character-sheet and location cards have soft rounded corners (24 px). Clear both on f639.
- Fan: three tilted cards, tilt -8, 0, +8 degrees with gaps, over the dark studio. The full-height centre card pops first and sits on top. Exit on f936. Behind the script "location.".
- Cards must move. A still PiP over 0.3 s was judged a frozen picture. Use stock video clips cropped to the card box.

## Shot selection

- **Stock video first** (`plastic stock "<subject and action>" --video`, tall aspect where available). Photos only where the original holds a still, and even then add a slow push or drift.
- **Every shot must move.** After building, check every span: render two frames 0.25 s apart and compare. Zero pixel motion in a span was the top complaint of round 4
  (65, 74, 48, 46 frame spans).
- **One consistent host.** One person, one room, one outfit. Search for a 30 s+ talking-head clip, or several clips of the same person from one series. Chest-up close-up, head and shoulders
  about 60% of the window width, warm room, no laptop or desk in the foreground. Re-using one 13 s clip made it visibly repeat; a laptop caused a green strip, a grey bar and
  text peeking under it. Cut between a close-up and a medium shot (a snap-in on f16, a zoom-out on f215).
  With the creator's own footage, this is already solved: vary punch-in scale 1.05-1.9 at each cut, and use sharp segments only for the CTA.
- **Walk-out gag:** the host leaves frame and her room stays empty ("we're done here."), then she pops back. Matte her (`plastic cutout`), slide only the cutout out over a **clean plate**
  of the same room, ease it over 10-12 frames with a slight motion blur (not a rigid 4-frame slide). The plate must be real: a frame of the clip where she is out of shot,
  or a matching stock room. A mirrored, inpainted green blur ("Rorschach") was marked down. Never show black.
- The B-roll: bright, saturated, surreal, in the creator's niche. For the reference it was a road through green hills, a giant foot stomping with a cast shadow and camera shake,
  a tilt up to a giant against blue sky, a hand holding a tiny person, a roadside billboard. For yours: the surreal pictures the topic promises.
  Grade outdoor stock toward the muted cyan of the reference rather than hyper-saturated blue and green.
- A TV push-in: a realistic front-on wood CRT on a warm yellow wall at about 55% of the frame width, a 1-frame white screen flash (f273), the screen fills the frame at f278-280,
  a warm glow flash at 11.96-12.08 s.
- Never use frames from the creator's own reference video. Stock only for B-roll. Credit in `work/credits.txt`.
- No AI image generation unless the user asks.

## Audio

- Use the creator's own voice track, in sync, for the full length. No re-recording, no re-synthesis.
- No added clipping. Check `plastic audio loudness <project>`: the reference is -14 LUFS, LRA 4.5. If you must, export with `--target-lufs -14 --limiter-ceiling-dbtp -1`.
- No music bed unless the user asks, and then 18-22 dB under the voice.

## QA loop (run it every round)

1. After each batch of changes: `plastic look <project> --against <reference> --at <times> --sheet x.jpg`. Keep a change only if the frames get closer.
2. **Sweep the whole reel before export:** `plastic look <project> --against <ref> --range 0,<D> --every 0.25 --sheet a.jpg` (CLI `plastic look` has no 200-frame cap; MCP `look` caps at 200 frames per call when writing `sheet` or `out`, so use two calls there for a 73 s reel).
   Look at every tile for ghosts, double exposures, black inside the window and static spans. `look` times snap down to the exact frame export shows.
3. `plastic media measure` / MCP `measure_frame`: the window box and corner rows, the title boxes, a caption's position.
4. **Motion check on every span** (see Shot selection).
5. **Audit for stale layers after swapping footage** (see traps), then `plastic verify`.
6. `plastic code check <file> --width 1080 --height 1920 --fps 24 --duration <d> --at <t1,t2> --sheet x.png` on every template edit. It paints the exact frames. Use `--at` to see a specific frame.
7. Export with the settings above and listen for sync at 5 points (2, 15, 30, 50, 68 s on the reference).

Plastic features that help:

- `plastic cutout <project> <item> --track <id>` puts the matte on an existing track; `--in-place` sets it on the item itself. `plastic mattes <project> --range a,b` mattes only the
  behind-host range, repeatable. Never matte the whole reel: a round-2 build had 19 full-length cutout tracks for one behind-the-subject title.
- A deliberate 1-frame gap (a strobe) is marked with a timeline marker named `gap-ok`, written as `markers={[{"id":"m1","at":"18.22s","name":"gap-ok: strobe"}]}` in the TSX. `at` must be a string with `s`;
  a bare number is read as flicks. Then `verify` reports it as info and `--fix-joins` leaves it.
- `plastic project canvas`, `plastic media measure`, `plastic code check --at` (see above).
- `plastic download` with several URLs keeps going past a failed one.

## Known traps (from the judges and the friction log)

- **Stale layers after a host swap.** Old host clips and their cutout copies stayed on other tracks and showed through: a different woman double-exposed over the host (f439, f1674), a
  floating sticker on top, the old laptop host in a strobe. After any swap, `print_timeline` per track, delete every item that points at the old media or a cutout of it, and sweep with `look`.
- **Frozen stills.** A held photo with no push reads as a slideshow and was the largest cost in round 3.
- **An over-zoomed app push:** past 1.7x. And a 14-frame freeze before it.
- **A squircle that is too round:** matched with a measured profile, not a `border-radius`.
- **Type layer order:** "AND THAT'S IT." and the PiP cards belong in front of the host; only the opening words go behind. Putting them behind hid 85% of the cards.
- **Captions 2-8 frames early or late.** Lock to the transcript.
- **Neon pink strobe, a flat strobe, or a hard-cut blur-in.**
- **Condensed titles stretched too tall.** Fix the width fraction, not the size alone.
- **Black inside the window** at a slide or a walk-out. A stray 1-frame composite overlap (a leftover boot over the next shot) at a cut.
- **The host out of focus on the CTA.** Pick a sharp segment.
- **A fresh chat session forgetting the rules.** After reopening the editor `plastic app chat` may start a new session. Paste the hard rules and this file's path into the first message.
- **Chat said "still open" without retesting.** After a tool update, retest the old workaround.
- `plastic look` at a non-frame-exact time could draw video and code graphics from different frames in older builds; use frame-exact times (n / 24).
- An item whose end lands on a frame boundary can still draw on that frame: end a caption one frame earlier if the next shot must be clean.
- Inside the Plastic library outside the given project, or inside `.plastic/`, delivery files are refused: write `--out` into the project's `build/` or `media/`, or outside the library.
- Export bitrate accepts whole Mbps (`--bitrate 12`, `12M`) or kbps (`12000k`, rounded to whole Mbps), 1 to 1000 Mbps.

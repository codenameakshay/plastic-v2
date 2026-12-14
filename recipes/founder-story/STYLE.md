# Founder story reel: house style

A 9:16 founder-confession reel in the style of @archair.in (three reels studied, 21-28 s). Fast stock footage of a young founder,
yellow Helvetica captions with key words big, full-frame yellow cards for numbers and punch words, a synthetic voiceover
built phrase by phrase, a quiet music bed. Fast, deadpan, personal.

## Format

| Thing | Value |
|---|---|
| Frame | 1080x1920, 30 fps. Design units = px of a 1080-wide frame. |
| Length | 20-30 s. Set by the script: about 3.4-3.6 spoken words per second. |
| Export | `--bitrate 8`, about -14 LUFS, stereo. |

## Pictures

- Stock **video** first for every person shot: `plastic stock "<subject action setting>" --aspect tall --video` (Pexels). Try several phrasings. Then Pexels photos, `--aspect tall`, only where no video exists.
- Subject: a young South Asian man in colour doing what the line says (selfie, café, stage, packing orders, walking, laptop). No object-only shots, no black-and-white, no elderly or child stand-ins.
- **A hard cut every 0.75-1.0 s** (average 0.74-0.95 s). No cross-dissolves. At most 1-2 whip-pans with a real directional blur and a short whoosh (`plastic stock "whoosh" --audio`); see `plastic docs effects`.
- No colour grade. Mixed white balance is part of the look.
- A still that holds over about 0.3 s reads as a slideshow. Give it a push or pull of 8-12% plus small x/y/rotation wobble every 0.2 s. Prefer video.
- Generate an image only where stock cannot show it (the branded product, a screenshot). Keep credits in `work/credits.txt`.
- Show the product only in the product beat. Most beats are the founder.

## Captions (`templates/captions.tsx`)

- Yellow `#FCFC54` (r3 variant: `#FCFCA4`, sentence case, one word at a time), Helvetica Neue Bold 700, tracking -0.03em, no plate, no stroke, shadow `0 3px 10px #0000004D`.
- Centred horizontally, about 50% from the top. **Hard cut on and off, no animation.** Lowercase and no punctuation (r1/r2).
- 1-3 words per caption, 0.3-0.6 s each. A caption changes about every 0.3-0.5 s.
- Size tiers in px of a 1080-wide frame: filler 86, normal 130, key word 175, hero number 250. Key words (numbers, "everyone", "no money", "everyday") get the big tiers.
- Caption what the voice says. Drop function words the voice skips. Keep the written form (`kharid lo`, `₹10,00,000`) even if the voice says it another way.
- The first caption is on screen in frame 1.
- Numbers: Indian grouping `₹10,00,000`, `15,000`, `14 hrs`, `4000`, `₹0`, `10th december`, `pls`.

## Cards (`templates/card.tsx`)

- Full-frame yellow `#F9FC8E` (r3: `#FEFDA7`) with olive text `#646800` (r3: `#747400`), Helvetica Neue Bold, tracking -0.04em.
- Words 130-230 px (r1/r2); 350-400 px (r3). One word under the other, landing hard.
- Used for the hook number, the turn ("messed it all up"), the big stake ("₹0"), the date ("2 days"), the ask ("fix my mistakes").
- Hold every card word at least 0.25 s. A small portrait inset (about 25% of the width, no border, no shadow) may sit below the words for a screenshot or product.
- Place cards on their own track above the footage. A card is a whole shot: it takes the place of a cut.

## Voice and music

- Voice: `plastic voice --engine elevenlabs`. A young Indian-English male, deadpan and fast. Build it **phrase by phrase** (one call per phrase) so key words land on the beats, and place each take on the narration track. ElevenLabs word timings drive captions and cuts. Write brand names phonetically for TTS ("Ark hair clay"); captions keep the written form. Each take is levelled to about -20 LUFS on placement.
- Transcribe the result to check every word.
- Music: a real upbeat instrumental bed: `plastic stock "<mood> instrumental" --audio --category music`. Volume so it sits **18-22 dB under the voice** (about volume 20 against a voice at 100-150%). Drop it for dramatic pauses, run it to the last frame, 0.3 s fade-out. Add a very quiet room tone on a third track so pauses are not dead silent.
- Check `plastic audio loudness <project>` (MCP `measure_loudness`): about -14 LUFS, LRA 2-4. Use `plastic audio compress` (MCP `compress_audio`) on speech and `--target-lufs -14 --limiter-ceiling-dbtp -1` on export if needed.

## Beat structure (fractions of the reel length D)

`structure.json` has the same beats with the cut and caption counts. All three source reels follow it:

| Beat | From | To | What |
|---|---|---|---|
| Hook | 0 | 0.19 D | A number or a surprise in frame 1. Fast shots, 0.3-0.7 s. Ends on the product claim. |
| Turn | 0.19 | 0.23 | A yellow card with the punch ("messed it all up"). |
| Confession | 0.23 | 0.35 | What is wrong, in close macro or founder shots. |
| Defence | 0.35 | 0.55 | The product: what it does, the proof number (`14 hrs`). Product shots, inset, a card with the number. |
| Stakes | 0.55 | 0.66 | The personal cost (`₹0`, `4000 units`, debt). |
| Ask | 0.66 | 0.78 | "So this is my way of asking..." / "so pls kharid lo yaar" in Hinglish. |
| CTA | 0.78 | 1.0 | The date or the link, one long selfie (up to 2.3 s), then "check us out, bye bye". The last shot may be a card. |

## Tracks, top to bottom

Captions (one `captions.tsx` clip, or native text items), Cards (one clip per card), Insets, Video (stock cuts), then audio: Narration, Music, Room tone.

## Templates

Copy a template into the project, edit the `CONFIG` object at the top of the function only, add it with `plastic graphic` or `apply_timeline`, and run `plastic code check <file> --width 1080 --height 1920 --sheet <png>` on every edit.
Native text items (`<text>` with `fontFamily="Helvetica Neue"`, weight 700, `shadowBlur=10`) are an equal choice for captions; use one or the other, not both.

## Known traps (from the judges)

- Captions that run early or late. Lock each chunk to the voice onset (the ElevenLabs word time).
- A frozen still held for more than about 0.3 s. Judges count it as a slideshow.
- Glow on text. The style has none, only the faint shadow.
- A yellow caption on a bright spot disappears. Move the shot or the caption.
- Insets placed over the face, or too small. A 22%-wide product inset was marked down; aim for 35–55%.
- Dead silence in the pauses, or a music bed that drops out between words.
- TTS misreading the brand name. Spell it phonetically for the voice only.
- A dark strip at a whip-pan's midpoint, from too little scale or too long a slide.
- The wrong person for the role: elderly, a child, black-and-white, or an object-only shot.
- Missing a caption the style shows, or adding one it skips.
- Exporting at the default bitrate.

# Lyric collage reel: house style

A 1:1 lyric reel in the style of a recreated Hindi reel ("Rakhlo tum chupake", 14.6 s, 1080x1080, 30 fps). The picture is
a crimson paper-craft collage. Lyric words land on the beat. Handwritten lines write themselves on. The camera never sits still.
Everything here works for any song: take the times from the song, not from this file.

## Look (exact values)

| Thing | Value |
|---|---|
| Frame | 1080x1080, 30 fps. Design units = px at 1080. |
| Background | Radial `#b33337` (centre, 48% down) to `#9f2d2e` (corners), plus 12% overlay grain so it does not band. |
| Lyric type | Flat warm off-white `#EFEAE5`. Crisp edges. **No glow, no bloom, no stroke, no shadow.** |
| Sans words | Poppins SemiBold (600). Hero word 150-160 px. Small words 60-65 px. Wide, rounded, geometric. Not a thin tall face. |
| Serif accents | Playfair Display italic 600, 60-65 px. For the soft or tender words. |
| Tilt | One small word is tilted about -12 degrees (counter-clockwise). |
| Handwriting | Thin, slanted, irregular monoline cursive, `#2b2723`. Cedarville Cursive (alternatives: Reenie Beanie, Homemade Apple, La Belle Aurore). About 100 px on the paper scene, about 66 px on the letter. Never a heavy or formal script. |
| Stars | Flat matte off-white five-point stars, 40-90 px. Not glittery, no glow. |
| Paper | Smooth warm kraft `#c9b99b`, fine deckled edge, rim `#e2d7c4`, soft red-brown drop shadow. |
| Envelopes | Aged cream `#e4d9c6` with a dark-red wax seal. The big open envelope is ivory with a deep V pocket and a cream `#f5ecde` letter. |
| Shadows | Cut-outs: `drop-shadow(0 8px 10px rgba(60,0,0,0.3))`. Warm, never black. |
| Roses | Two small, muted pink-grey sprigs with dark stems at 35-45% opacity, softly blurred, in opposite corners, clear of the text. No hard PNG edges. |

## Cut-outs (the collage)

Search stock (see the prompt). Every picture must be cut out onto transparency, then tinted toward the palette with a
CSS filter (`sepia(0.6-0.8) saturate(1.3) hue-rotate(-14deg)` on sofa and furniture).

- **Hero**: a person lounging or leaning back on a low sofa, full body, puffy jacket, light jeans, boots. One person-to-sofa scale for every scene. Warm beige or floral sofa, not purple.
- **Props**: a yellow-orange crate in perspective full of records, a phone, a vinyl, small toys, a cabinet. Group them compactly, slightly tilted as one cluster, lower third of the frame.
- Cut out with `plastic media cutout <project> <media> -o cut-<name>.png` (works on people and objects), add the PNG as media, then check the edge on a crimson patch. Soft halos show.

## Motion language

- **Push-ins** on everything: keyframes on one camera, smooth, no stall, no lurch. Slow zooms stay sharp (no blur).
- **Real motion blur** (`MotionBlur`, templates already use it) only on layers that really move fast: whips, flying envelopes, the person drop (vertical streak), the closing text exit. Never `filter: blur()` toggles. Samples: 8 for a drift, 16-24 for a text exit or a drop, 24-64 for a whip.
- **Letters** rise 40 px and fade in over 0.22 s, one letter at a time, with the word's first letter on the beat.
- **Handwriting** uses `WriteOn` with one `{start, end}` window per word and a pen nib on `writeOnPen`. The nib keeps a small wiggle and does not freeze between words.
- **Render cost**: keep every `MotionBlur` child at most frame size (1080x1080). Zoom with a transform on a frame-sized wrapper. Never draw a 4000 px scene inside MotionBlur. Check frames on a blur window after export.

## Beat structure (fractions of the song length D)

`structure.json` has the same table with the source's seconds. Map each beat to the matching lyric lines of the new song.
Cut on a downbeat or a word onset, not on the fraction itself.

| Beat | From | To | What |
|---|---|---|---|
| 1 Title | 0 | 0.20 D | Sofa scene. Hero word lands (letters rise), person sits in with a small tilt that levels out over 0.5 s. Two more words. Stars pop. Push-in to 1.8x by the end. |
| 2 Paper | 0.20 D | 0.50 D | Torn paper wipes in from the left edge behind two flying envelopes. 2 handwritten lines write on word by word. Slow push, then a whip to the right. |
| 3 Letter | 0.45 D | 0.72 D | Open envelope slides in (whip), smooth push-in, one handwritten line with the pen. Final zoom through the letter until cream fills the frame, then a hard cut. |
| 4 Ending | 0.72 D | D | Zoomed-out sofa scene pushes in. Person drops from the top with vertical motion blur (0.82 D). Last words reveal. A clockwise rotation (about 27 degrees, ease-in-out) starts at 0.89 D. Words streak outward with blur at 0.97 D. Holds the last frame. |

## Audio

The song is the soundtrack. Place it at 0 at full volume, trimmed or looped to the reel length, fade out over the last 0.3 s. No voiceover.
If the song has a drum hit on the drop, put the person drop on it.

## Export

1080x1080, 30 fps, H.264, `--bitrate 8`. Frame count = round(D x 30).

## Templates

Install the Google Fonts first (`plastic fonts install "Poppins"`, `plastic fonts install "Playfair Display"`, `plastic fonts install "Cedarville Cursive"`) before rendering so Chromium loads them instead of falling back to system fonts.

Each template is a self-contained `.tsx` graphic. Copy it into the project, edit the `CONFIG` object at the top of the function (never the layout code, except to swap a prop for a cut-out; see Known traps), add it as a code item with `plastic graphic` or `apply_timeline`, and run `plastic code check <file> --width 1080 --height 1080 --sheet <png>` on every edit.
`assets` for `collage.tsx` is a `{ name: mediaId }` map on the code item.

| File | Use |
|---|---|
| `templates/background.tsx` | Crimson grain background, bottom track, whole reel. |
| `templates/lyrics.tsx` | Lyric words with the letter rise and the closing outward streak. One per scene or one for the whole reel. |
| `templates/collage.tsx` | Cut-outs on a camera with push-ins, drop-ins and the closing rotation. |
| `templates/paper-note.tsx` | Torn paper, flying envelopes, handwritten lines. |
| `templates/envelope-letter.tsx` | Open envelope, written line with a pen, zoom through the letter. |

Handwritten lines must be Latin script (transliterate Hindi, as the original does). For another script, pick a script font with `plastic fonts search` and set `slant` to 0 on `WriteOn` if it is not cursive.

## Known traps (from the judges)

- Glow or bloom on text or stars. The style is flat.
- An all-direction blur toggled on and off for camera moves. Use `MotionBlur` along the move instead.
- A cut-out in the wrong pose or scale for its role, such as a standing person where the scene needs one lounging. Keep one person-to-prop scale.
- The envelopes and pen in `paper-note.tsx` and `envelope-letter.tsx` are inline SVG, a starting point only: the style uses photographic cut-outs. For a closer match, make a stock photo cut-out with `plastic media cutout`, add it as an asset, add `assets` to `Graphic({ time, width, height, assets })`, and draw it with an `<img src={assets.<name>.url} />`.
- A pink fade into the final cut.
- Upright, heavy script with the letters spaced apart, or a clip wipe in place of `WriteOn`.
- A 4000 px wrapped scene in 64 `MotionBlur` samples, which costs up to 2 minutes a frame. Wrap frame-sized layers and use 16–24 samples.
- Reveals and pans 3–9 frames late after a big cut. Check the frames around every cut.
- A missing letter in a lyric word. Check every word against the lyrics.
- Dropped layers that flash in the export. Look at the flash frames after export.

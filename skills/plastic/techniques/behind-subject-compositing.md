# Put type behind the subject

Plastic uses Apple Vision to make mattes for overlapping footage. Behind-subject caption presets and `plastic mattes` use person mattes. To isolate a non-person object such as a product, car, food, or pet, pass `--subject object` to `plastic cutout`, `plastic media matte`, or `plastic media cutout`.

For a new edit, choose `behind-subject-v2` so the person can cover the decorative lettering without hiding the speech. Use `captionPresetId="classic-v2"` for the same protected speech in custom TSX.

```sh
plastic audio captions ./demo.plastic --preset behind-subject-v2 --apply
```

## Synced captions

Use a project with transcript words between 2.5 and 4.5 seconds and a visible speaker in the footage. This example keeps the original behind-subject treatment when matching a saved edit:

```sh
plastic audio captions ./demo.plastic --preset behind-subject --apply
plastic look ./demo.plastic --at 2.5,3.5,4.5 --sheet occlusion.jpg --out occlusion
```

Plastic saves the bindings with the captions. If a bound matte file exists and covers the needed source range, Plastic reuses it. Before it starts Apple Vision, Plastic reports the total source duration it will process.

If a saved matte file goes missing, CLI `look` draws the synced captions in
front and reports the missing file. It does not save this change. Apply the
preset again to restore the matte before export.

Choose a style from the [caption preset gallery](previews/caption-presets.jpg). The gallery shows type on a neutral plate. Check matte coverage on your own footage.

Use `behind-subject-v2` for one large decorative word behind the speaker. The complete phrase stays in front. If a matte is unavailable, the decorative word is omitted. Other v2 presets, such as `landmark-v2` and `poster-stack-v2`, are foreground styles. Unsuffixed IDs keep the original compositing. MCP `caption_from_transcript` uses the same presets and prepares mattes with `apply: true`.

## Custom captions

For a hand-written caption instead of synced captions, print the timeline to `timeline.tsx`. Add the caption to a track above the footage. With `fallback: "front"`, the caption remains visible until the matte is ready. This example uses the original Classic treatment to make it easy to see what the cutout covers.

V2 speech stays in front even when you set `mode: "behind-subject"`. For artwork other than the one-word decoration in `behind-subject-v2`, add a separate graphic that does not repeat the spoken phrase.

```jsx caption.tsx
<caption
  id="opening-line"
  name="Opening line"
  start={2}
  end={5}
  captionText="Make space for the idea"
  captionPresetId="classic"
  captionPosition="center"
  captionComposition={{ mode: "behind-subject", fallback: "front" }}
/>
```

Apply the edited timeline and prepare missing mattes before using `look`.

```sh
plastic source apply ./demo.plastic timeline.tsx
plastic mattes ./demo.plastic
plastic look ./demo.plastic --at 2.5,3.5,4.5 --sheet occlusion.jpg --out occlusion
plastic preview ./demo.plastic --from 2 --to 5
```

## Code graphics

Set the same composition mode on a `<code>` item. Keep the graphic's root transparent so the original footage remains visible outside the graphic.

```jsx graphic.tsx
<code id="stripe" name="Stripe" start={2} end={5}
  captionComposition={{ mode: "behind-subject", fallback: "front" }}
  codeComposition={{
    width: 320,
    height: 180,
    source: "export default function Graphic({ width }) { return <div style={{position:'absolute',left:0,top:70,width,height:40,backgroundColor:'#00ff00'}} />; }",
  }}
/>
```

Replace the caption in the example above with the graphic. Run the same apply, matte, and review commands. Preview and export prepare missing mattes by default.

`mattes` makes a cutout only where a clip overlaps the graphic's own time range, and trims each cutout to that overlap. Cutouts of clips on one source track share one Cutout track while they do not overlap. A graphic that spans a whole reel but draws only in parts needs `--range FROM,TO`, in timeline seconds. Repeat it for each part: `plastic mattes ./demo.plastic --range 2,5 --range 12,14`. Ranges only narrow the work. Render and export still prepare the other spans of a behind-subject item unless you pass `--no-mattes`.

## Review a new occlusion edit

Before a matte is ready, `look` draws captions and graphics with `fallback: "front"` in front. It does not compute a matte. To review or deliver a saved edit without an open window, run preview or export. These commands prepare missing mattes and save the bindings. Later renders reuse a binding that covers the same source range.

```sh
plastic preview ./demo.plastic --from 2 --to 5 --out prepared-review.mp4
plastic export ./demo.plastic prepared-export.mp4 --from 2 --to 5 --size 320x180
```

## Other layers

For a stack of graphics without `captionComposition`, make a separate person-only copy of the original clip. The example assumes the original timeline item has ID `clip`.

```sh
plastic cutout ./demo.plastic clip
plastic source print ./demo.plastic --tsx > timeline.tsx
```

Place the Cutout track above the graphics and keep the original clip below them.

By default each copy goes on its own new Cutout track, and a generated timeline that you apply again deletes those tracks. To keep the copy on a track you own, pass `--track <id>`. The command fails, and changes nothing, if the copy would overlap an item on that track. To set the matte on the clip itself, pass `--in-place`: the clip then shows only the person, so use it for a clip that is a person-only layer. The JSON output gives `item`, `track`, `matte`, `first`, and `tsx`. `tsx.attribute` is the exact `plastic={...}` attribute that a generator script can put on a TSX element to reproduce the matte. Apply the edited TSX with `plastic source apply ./demo.plastic timeline.tsx`. Use the same `look` command to check that the person covers the graphics and the original background shows through.

## Bake an ordinary layer

Use this separate workflow when you need a flat video file. It assumes `plate.mp4` is a six-second source and `title.png` is a full-frame transparent title. Keep the mask and footage on the same source clock. If you cut a source range, cut the footage and mask to the same range before you run the composite. The detached mask does not change timeline items.

```sh
plastic media matte ./demo.plastic plate.mp4 --occlusion --from 0 --to 6 --out subject-mask.mkv
```

The filter draws the title over the background copy, then places the masked foreground copy on top. It keeps audio from the original plate. The output is a new file. Use [media](../commands/media.md) to add it to the project if needed.

```sh
ffmpeg -nostdin -i plate.mp4 -i subject-mask.mkv -i title.png \
  -filter_complex '[0:v]split[bg][fg];[1:v]format=gray[mask];[fg][mask]alphamerge[person];[bg][2:v]overlay[titled];[titled][person]overlay=shortest=1[out]' \
  -map '[out]' -map '0:a?' -c:v libx264 -c:a aac with-title.mp4
```

## Cut out an object

Pass `--subject object` to isolate a foreground object instead of a person on macOS 14 or later. The default is `--subject person`.

```sh
plastic cutout ./demo.plastic clip --subject object
plastic media matte ./demo.plastic product.mp4 --subject object --from 0 --to 4 --out object-matte.mp4
plastic media cutout ./demo.plastic sneaker.png --subject object --out sneaker-cutout.png
```

Object mode uses Apple Vision's foreground instance mask. On the first frame it picks the largest, most central object, then matches each next frame by mask overlap so the cutout stays locked to the same object. If no foreground object is found, the command fails instead of writing an empty matte. Person and object mattes use separate cache entries.

MCP `matte_media` accepts the same `subject` option (`"person"` or `"object"`).

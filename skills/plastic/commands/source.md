# Timeline source

```sh
plastic source print ./demo.plastic --tsx > timeline.tsx
plastic source print ./demo.plastic --from 20 --lines 40
plastic source check ./demo.plastic timeline.tsx
plastic source apply ./demo.plastic timeline.tsx --expect-rev 0123456789ab
```

Replace the example hash with the `plastic:rev` value you printed. `check` reports operations, conflicts, and diagnostics without saving. `apply` merges TSX changes against the saved revision in the file header. With no header, the file is taken as a complete timeline. `--prefer editor` keeps the editor's version of same-item conflicts. An unrelated change is not a conflict. `--expect-rev` rejects any intervening save before applying.

Project writes from the CLI and MCP refuse while an open editor has a different, older, or unverified build. Restart Plastic to update, or close the editor and retry. MCP returns this refusal as a tool error; there is no force override.

If you omit the file, `check` and `apply` read the bundle's `timeline.tsx`.
Every project save regenerates that file. Edit a separate copy if you need to
keep a draft through other edits. An explicit file path resolves relative media
beside that file. Use `-` for stdin, which resolves relative media inside the bundle.

Without `--tsx`, `print` returns JSON with `revision` and `project`. Applying JSON replaces the project rather than merging item edits. Use `--expect-rev` if you must apply JSON.

`--from` and `--lines` select canonical TSX even without `--tsx`. Lines start at 1. With `--json`, the reply includes `source`, the selected line bounds, the total line count, and the revision.

An item draws on every frame from its `start` up to, but not including, its `end`. To cut on a frame, write the time as `frame/fps` with full precision (`439/24` is `18.291666666666668`) on both items. Plastic snaps times within 1 µs of a frame to it, so six decimals are enough. A time rounded to 4 decimals (`18.2917`) lies 0.3 ms past the frame, and the earlier item still draws on that frame.

```tsx
export default (
  <timeline aspect="16:9">
    <track kind="video" name="Titles">
      <text start={0.5} end={3} textContent="Opening" fontSize={72} color="#ffffff" />
    </track>
    <track kind="video" name="Video">
      <clip src="interview.mov" start={0} end={12.5} in={3} out={15.5} />
      <image src="cutaway.png" start={12.5} end={15} />
    </track>
    <track kind="audio" name="Music">
      <audio src="bed.wav" start={0} end={15} volume={25} audioFadeOut={{ duration: 1 }} />
    </track>
  </timeline>
);
```

Sizes and positions are design pixels: 1/1080 of the frame height at any export size. On a 1080x1920 frame, `fontSize={55}` draws text about 98 px tall, and `transform` `x` and `y` move an item that many design pixels from the frame centre. An image or clip without a transform covers the frame. An explicit `scale: 1` fits the whole picture inside the frame, so a picture with a different shape needs a larger scale to cover it. A line of text never draws wider than 90% of the frame: a larger `fontSize` shrinks to fit, so 570 can look the same as 380. For a bigger word, keep `fontSize` within the fit and enlarge the item with `transform` `scale`. `crop={{left:10, top:0, right:10, bottom:0}}` trims each edge by a percentage (0–100) of the picture, not pixels. Text shadows use `shadowColor`, `shadowBlur`, `shadowOffsetX` and `shadowOffsetY`. `nits={1000}` on an image, text, clip, or code item (not a caption) shows its white at that many nits in an HDR export instead of 203 (HLG reference white); it must be above 0, clips at 1000, and SDR ignores it. See export.md. An audio clip's speed is `playbackSpeed`. Check and apply list any attribute Plastic keeps but cannot render under `unrendered`; export refuses those items, so fix the spelling.

The first track draws above the next. Existing IDs carry identity through edits. An item without an ID gets a new one. Removing an item from a complete source file removes it from the timeline. Keep any `plastic` attributes in the printed source that you do not intend to change.

Use literals for attributes. A string in braces supports escapes, such as `textContent={"First line\nSecond line"}`. Use `--eval` for trusted generator scripts with loops or variables. This runs the script locally. Do not evaluate untrusted source.

```sh
plastic source check ./demo.plastic generator.tsx --eval
plastic source apply ./demo.plastic generator.tsx --eval
plastic set ./demo.plastic title '{"look":{"opacity":0.5}}'
plastic set ./demo.plastic title '{"transform":{"x":40,"scale":1.5}}'
plastic edit ./demo.plastic --ops ops.json --dry-run
```

`<caption>` carries `captionText` and `captionWordTimings`. On an `adjustment` track, `<adjustment>` changes tracks below it. `<code>` holds a TSX graphic and `<shader>` holds a GLSL fragment effect. See their dedicated guides before editing those elements.

## Find items in a large timeline

For a 231.9 to 234 second excerpt, add `--from-time 231.9 --to-time 234` to the print command. An item must start before the end of the range and end after its start. Printed items keep their full times. Omit either bound to leave that side open. Use `--tracks "Titles,Video"` to select tracks by ID or exact name.

Use `--grep "Opening title"` to search item IDs, names, displayed text, and media names or IDs. Search ignores case and treats the text literally. Combine search with the time and track filters to narrow the result.

Over MCP, use `from_time` and `to_time` in seconds, `tracks` as an array of strings, and `grep` as a string. Keep the same filters and `rev` when paging. Line numbers do not count the repeated excerpt notice.

Filtered output is a read-only excerpt. Do not save it as `timeline.tsx` or apply it as a whole timeline. Copy an exact item anchor to `edits` with the printed revision. Over MCP, run `check_timeline` before `apply_timeline`.

## Color

The TSX header lists project LUTs. Use a listed `luts/…` path in
`colorGrade.lut.file`. To import a new `.cube` file, use an absolute path,
a path relative to the TSX file, or one that starts with `~/`.
Check lists the copy it would make. Apply keeps a valid copy even if another
error rejects the timeline.
If a grade field is malformed, the diagnostics name the field. Valid
fields still apply. An unusable LUT file is an error.

## Replacement clip audio

`audioSrc` on a `<clip>` selects which media supplies its sound. `src` still selects the picture. Use audio with the same source clock as the picture.

```tsx
<clip id="interview" src="interview.mov" audioSrc="interview-compressed" start={0} end={12.5} in={3} out={15.5} />
```

The override uses the clip's trim, speed, volume, and fades. If the audio ends before the picture, the rest is silent. Remove `audioSrc` or set `audioSrc={null}` to restore the original sound. If the clip has `muted`, remove it to hear sound again.

## Camera and screen layouts

A `layout` track holds timed layout and zoom windows. Put the camera and screen clips on separate video tracks. Bind their track IDs to the preset's zero-based slots. The first video track still draws on top, so place the inset above the background for PiP.

```tsx
<timeline aspect="16:9">
  <track id="layout" kind="layout" name="Layout">
    <adjustment id="split" start={2} end={4} adjustmentKind="layout" layoutPresetId="split-horizontal" layoutSlots={[{slotIndex:0, trackId:"screen"}, {slotIndex:1, trackId:"camera"}]} />
    <adjustment id="pip" start={4} end={6} adjustmentKind="layout" layoutPresetId="pip-bottom-right" layoutSlots={[{slotIndex:0, trackId:"screen"}, {slotIndex:1, trackId:"camera"}]} />
    <adjustment id="push" start={4.2} end={6} adjustmentKind="zoom" zoomScale={1.4} zoomCenterX={0.5} zoomCenterY={0.5} zoomEaseDuration={0.8} />
  </track>
  <track id="camera" kind="video" name="Camera">
    <clip src="camera.mp4" start={0} end={6} />
  </track>
  <track id="screen" kind="video" name="Screen">
    <clip src="screen.mp4" start={2} end={6} />
  </track>
</timeline>
```

Before the first window, the camera uses its ordinary framing. Each slot fills its rectangle and clips the excess. Layout windows switch at `start` and stop at `end`. A layout change has a brief opacity dip. `split-horizontal` and `split-vertical` show two shots, `3up-horizontal`, `3up-vertical`, `4up-horizontal` and `4up-vertical` show three or four in a row or column, `grid-2x2` shows four in a grid, and `hero-top`, `hero-bottom`, `hero-left` and `hero-right` give one shot half the frame and two shots a quarter each. `split-vertical` puts slot 0 on top. PiP puts the background in slot 0 and the inset in slot 1. The selected corner can be `pip-bottom-right`, `pip-bottom-left`, `pip-top-right`, or `pip-top-left`.

Zoom applies after layout and leaves captions fixed. `zoomScale` is a factor (default `1.5`). The focal coordinates default to `0` at the center and use `-1` and `1` at the edges of each axis. `zoomEaseDuration` gives seconds per ramp (default `0.75`, shortened for short windows).

To change a window, edit its attributes in TSX or select it in the editor inspector. Click the Layout track name to list its windows. A preset change keeps the existing bindings. A slot number outside the selected preset has no effect.

## Edit exact text over MCP

Over MCP, `print_timeline` pages by one-based line number. Pass the first page's `plastic:rev` as `rev` when requesting the next page. Exact `oldText` anchors must match once and must not overlap. If one anchor is missing, repeated, or overlaps another, no edit in the batch applies. Pass the edits to `check_timeline`, then `apply_timeline`.

For a project with one title named `Opening`, send these tool calls in order. Replace the example revision in each call with the value from the first reply.

```json mcp
[
  {"name":"print_timeline","arguments":{"project":"./demo.plastic","from":1,"lines":5}},
  {"name":"print_timeline","arguments":{"project":"./demo.plastic","rev":"0123456789ab","from":6,"lines":5}},
  {"name":"check_timeline","arguments":{"project":"./demo.plastic","rev":"0123456789ab","edits":[{"oldText":"textContent=\"Opening\"","newText":"textContent=\"Second cut\""}]}},
  {"name":"apply_timeline","arguments":{"project":"./demo.plastic","rev":"0123456789ab","edits":[{"oldText":"textContent=\"Opening\"","newText":"textContent=\"Second cut\""}]}}
]
```

## Keep the editor's change in a conflict

After you edit a printed file, run `check` before you apply it. If the editor changed the same item and you want to keep the editor's version, use `--prefer editor`. Changes to other items in the file still apply.

```sh
plastic source check ./demo.plastic timeline.tsx
plastic source apply ./demo.plastic timeline.tsx --prefer editor
```

## Keep literal text and extra attributes

Use braces for JS string escapes. A quoted JSX attribute keeps the backslash and raises a `literal-escape` warning. Extra item attributes survive a print and apply cycle but do not change the drawing.

```tsx literal.tsx
export default (
  <timeline aspect="16:9">
    <track id="titles">
      <text id="literal" start={0} end={1} textContent="First\nSecond" extraNote={{tag:"review", score:2}} />
      <text id="escaped" start={1} end={2} textContent={"First\nSecond"} />
    </track>
  </timeline>
);
```

```sh
plastic source apply ./demo.plastic literal.tsx
plastic source print ./demo.plastic --tsx > timeline.tsx
plastic source apply ./demo.plastic timeline.tsx
```

## Draw one layer in front of another

The first track draws on top when items have the same `zIndex`. A higher `zIndex` draws in front even on a lower track.

```tsx stack.tsx
export default (
  <timeline aspect="16:9">
    <track id="first">
      <image id="red" src="./red.png" start={0} end={2} />
    </track>
    <track id="second">
      <image id="blue-default" src="./blue.png" start={0} end={1} />
      <image id="blue-front" src="./blue.png" start={1} end={2} zIndex={1} />
    </track>
  </timeline>
);
```

```sh
plastic source apply ./demo.plastic stack.tsx
plastic look ./demo.plastic --at 0.5,1.5 --width 160 --out stacked
```

## Fill a placeholder before export

A pending item reserves its ID and time span. It draws nothing, appears in the verification report, and blocks export. To fill it, keep its ID, add the content, and remove `pending`.

```tsx placeholder.tsx
export default (
  <timeline aspect="16:9">
    <track id="titles"><text id="opening" start={0} end={1} pending /></track>
  </timeline>
);
```

```sh
plastic source apply ./demo.plastic placeholder.tsx
plastic verify ./demo.plastic
plastic export ./demo.plastic opening.mp4
```

## Fit a reference grade during source apply

Put `match` inside `colorGrade` to fit one shot against a reference image. A relative reference path resolves beside the TSX file. `check` measures the result without saving. `apply` saves the fitted grade, and the next print contains its values instead of the request. For a portable file LUT, see [the LUT workflow](../techniques/color-grading.md#apply-a-lut-from-a-file).

```tsx match.tsx
export default (
  <timeline aspect="16:9">
    <track id="picture">
      <image id="shot" src="./shot.png" start={0} end={2} colorGrade={{match:{reference:"./reference.png",strength:0.8}}} />
    </track>
  </timeline>
);
```

```sh
plastic source check ./demo.plastic match.tsx
plastic source apply ./demo.plastic match.tsx
plastic source print ./demo.plastic --tsx > timeline.tsx
```

## Match a video or a graded timeline frame

Set `match.reference` to a media ID, a unique media name, or a file path. For a video reference, set `at` to pick a source second. Without it, Plastic samples across the video. Set `match.frame` to use the picture at a timeline second. The fit uses the reference picture's own grade and any adjustments that affect only the reference. It leaves out adjustments above the target that span both the target and the reference, so the match does not bake in a grade the target already gets. Even if an adjustment covers only part of the target, the fit treats it as shared if it also grades the reference.

Use a clip or image to change one shot. Use an adjustment to match the picture under it across the adjustment's range. In this example the adjustment matches a frame at 1.5 seconds in an external `ref.mp4`. The second shot matches the graded image at 2.5 seconds. The video reference stays outside the project media list.

Save the example as `matches.tsx`. Supply a cool `shot.png` and a two-second `ref.mp4` that turns warmer after 1.25 seconds.

```tsx matches.tsx
<timeline aspect="16:9">
  <track id="grade" kind="adjustment">
    <adjustment id="section-grade" start={0} end={1} colorGrade={{match:{reference:"./ref.mp4",at:1.5}}} />
  </track>
  <track id="picture">
    <image id="first" src="./shot.png" start={0} end={1} />
    <image id="second" src="./shot.png" start={1} end={2} colorGrade={{match:{frame:2.5}}} />
    <image id="target" src="./shot.png" start={2} end={3} colorGrade={{wheels:{gain:{r:0.26,b:-0.12}}}} />
  </track>
</timeline>
```

```sh
plastic source check ./demo.plastic matches.tsx
plastic source apply ./demo.plastic matches.tsx
plastic source print ./demo.plastic --tsx > timeline.tsx
plastic look ./demo.plastic --at 0.5,1.5,2.5 --compare --width 160 --out match-review
```

Read the before and after distances for each match. Make sure that the printed file contains editable grade values, not a live link to the reference. Compare the second and third frames to see how closely the new grade matches the existing one.

## Hold the last video frame

This example uses a three-second video with media ID `source`. Save the example as `hold.tsx`.

```tsx hold.tsx
export default (
  <timeline>
    <track id="picture">
      <clip id="extended" src="source" start={0} end={4} muted />
    </track>
  </timeline>
);
```

```sh
plastic source check ./demo.plastic hold.tsx
plastic source apply ./demo.plastic hold.tsx
plastic look ./demo.plastic --at 0.5,2.9583333333333335,3.5 --width 160 --out held
```

Check and apply report a source-overrun warning. The last two images match for a 24 fps source: Plastic holds the final picture. Trim the clip to the source end if you need `verify` to pass.

## Reframe a source when the aspect changes

Use a wide still named `wide.png`. Save this timeline as `square.tsx`. The first image fills the square frame and crops the sides. The second image retains its explicit scale.

```tsx square.tsx
<timeline aspect="1:1">
	<track id="picture">
		<image id="fitted" src="./wide.png" start={0} end={1} />
		<image id="authored" src="./wide.png" start={1} end={2} transform={{scale:0.5}} />
	</track>
</timeline>
```

Save the wide version as `wide.tsx`. Keep the IDs so that this apply updates the same items. The first image refills for the new aspect. The second keeps the same explicit scale.

```tsx wide.tsx
<timeline aspect="16:9">
	<track id="picture">
		<image id="fitted" src="./wide.png" start={0} end={1} />
		<image id="authored" src="./wide.png" start={1} end={2} transform={{scale:0.5}} />
	</track>
</timeline>
```

```sh
plastic source apply ./demo.plastic square.tsx
plastic look ./demo.plastic --at 0.5,1.5 --width 160 --out square
plastic source apply ./demo.plastic wide.tsx
plastic look ./demo.plastic --at 0.5,1.5 --width 160 --out wide
```

## Change aspect with a layout and a manual keyframe

An image on a track bound to a layout uses the slot's crop while the layout is active. Plastic recalculates automatic framing on the first video track and on tracks bound to a layout when the aspect changes. If you change an item's framing keyframes in the same edit, Plastic keeps those authored values.

Use a 320×90 still named `panorama.png`. Save this edit as `layout-frame.tsx`.

```tsx layout-frame.tsx
<timeline aspect="16:9">
  <track id="foreground" kind="video">
    <image id="manual" src="./panorama.png" start={3} end={4} />
  </track>
  <track id="picture" kind="video">
    <image id="fitted" src="./panorama.png" start={0} end={3} />
  </track>
  <track id="layouts" kind="layout">
    <adjustment id="split" start={1} end={2} adjustmentKind="layout" layoutPresetId="split-horizontal" layoutSlots={[{slotIndex:0,trackId:"picture"}]} />
  </track>
</timeline>
```

```sh
plastic source apply ./demo.plastic layout-frame.tsx
plastic source print ./demo.plastic --tsx > timeline.tsx
plastic source check ./demo.plastic timeline.tsx
plastic source apply ./demo.plastic timeline.tsx
plastic look ./demo.plastic --at 0.5,1.5,2.5,3.25,3.75 --width 160 --out layout-frame-review
```

After printing, change `aspect` to `9:16`. Add these keyframes to the `manual` item before checking and applying:

```tsx framing-keys.tsx
keyframeTracks={[{property:"scale",keyframes:[{time:0,value:0.5},{time:1,value:1.5}]}]}
```

Look at the fitted image before, during, and after the split. The picture on the second video track fills the canvas outside the split and only its slot during the split. The last image grows with its authored keyframes without filling the portrait canvas.

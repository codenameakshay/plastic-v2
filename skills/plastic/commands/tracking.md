# Track a point or faces

Tracking follows a point you pick on one source frame, or every face, through a
video item. Pins, tracked masks and face blur read the cached path. Tracking
runs Apple Vision on macOS and never changes the source.

## Track a point

```sh
plastic track ./demo.plastic clip --at 3.2 --point 0.51,0.4,0.08
plastic track ./demo.plastic clip --at 3.2 --point 0.51,0.4 --refresh
```

`--at` is the source second of the frame where you pick the point. `--point`
is `x,y[,size]` in source-normalised units, with 0,0 at the top left and 1,1 at
the bottom right. `size` is the width of the patch that is tracked; it defaults
to 0.06. Pick a spot with visible detail, such as a corner, a logo or an eye.

Plastic tracks forward to the end of the source and back to its start. Vision
finds the region frame to frame, and a fit of the picked patch places the point
to a fraction of a pixel. The result lists `frames`, `trackedFrames` and `lost`:
each lost run gives its first and last frame in source seconds. On a lost frame,
a pin or tracked mask holds the last good position.

The result is cached per source file, picked point and tracker version. Run the
command again to reuse it. Use `--refresh` to recompute.

## Pin a title, graphic or image to the point

Paste the `pin` value from the result into a `text`, `code` or `image` item.
The `point` must match the tracked one exactly.

```tsx pin-title.tsx
<text id="label" start={0} end={4} textContent="Look here" pin={{clip:"clip",point:{at:3.2,x:0.51,y:0.4,size:0.08},offset:[0,-80]}} />
```

The item's centre follows the point on screen, through the followed clip's
stabilization, crop, fit, scale, rotation and position. `offset` moves it in
design pixels (the 1920x1080 frame), so `[0,-80]` keeps the title 80 pixels
above the point. The pin replaces the item's own x and y. Transitions and layout
slots of the followed clip are not followed.

When you split the followed clip, the pin moves to the piece that holds the
picked frame. When the followed clip is deleted, the item stays at its own x and
y, and `verify` warns `item <id>: pin targets missing clip <clip>`.

## Move a mask with the point

Add `track` to a clip's mask. The mask keeps its shape and moves by how far the
point moved from its pick frame.

```tsx tracked-mask.tsx
<clip id="clip" src="clip" start={0} end={4} in={0} mask={{shape:{type:"ellipse",x:0.51,y:0.4,w:0.2,h:0.3},feather:24,track:{at:3.2,x:0.51,y:0.4,size:0.08}}} />
```

## Blur faces

```sh
plastic track ./demo.plastic clip --faces
```

Plastic detects faces on every frame and caches the boxes, up to four per
frame. A face missed for up to six frames between detections keeps its last
box. Then add face blur to the clip:

```tsx face-blur.tsx
<clip id="clip" src="clip" start={0} end={4} in={0} faceBlur={{amount:30,expand:1.3,style:"blur"}} />
```

`amount` is the blur radius, or the pixelate cell size, in design pixels.
`expand` grows each box about its centre; 1.3 adds 30 percent. `style` is
`blur` or `pixelate`. Pixels outside the boxes stay exactly as they were.

## MCP

Tool `track_media` takes
`{"project":"./demo.plastic","item":"clip","at":3.2,"point":[0.51,0.4,0.08]}`
for a point, or `{"project":"./demo.plastic","item":"clip","faces":true}` for
faces. Set `refresh: true` to recompute.

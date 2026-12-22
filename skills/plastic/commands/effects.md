# Pro effects on a clip

Pro effects are saved under `look.fx` and print as one flat TSX attribute each,
such as `keyer`, `mask`, `secondary`, `denoise`, `cornerPin` and `glow`. They
work on video, image and graphic items. Keyframes and easing are in [keyframes](keyframes.md). Export and the editor viewer draw the
same pixels.

## Set and show effects

The `fx set` command takes a JSON object of `look.fx` fields. Each field you name
replaces that whole effect. `null` clears it. Fields you leave out stay as they
are. One call is one undo step. A bad value changes nothing and says why.

```sh
plastic fx set ./demo.plastic clip '{"keyer":{"type":"chroma","color":"#00b140","tolerance":0.25,"softness":0.08,"spill":0.6}}'
plastic fx set ./demo.plastic clip '{"mask":{"shape":{"type":"ellipse","x":0.5,"y":0.45,"w":0.4,"h":0.5},"feather":24}}'
plastic fx set ./demo.plastic clip '{"keyer":null}'
plastic fx show ./demo.plastic clip
```

Over MCP, `set_effects` takes the same object as `effects`.

## Units

- Shape positions and sizes are fractions of the source picture, y down. A
  rect or ellipse `x` and `y` are its centre.
- Feather, expand, sharpen radius, blur length, shadow distance and blur,
  stroke width and glow radius are design pixels: 1/1080 of the frame height.
- Angles are degrees. A shadow angle is where the light comes from,
  counter-clockwise from the right, as in Photoshop: 135 casts down and right.
- Amounts, tolerances, softness and opacity are 0 to 1.

## Effects

| Attribute | Fields | What it does |
|---|---|---|
| `logInput` | `"s-log3"`, `"v-log"` or `"apple-log"` | Converts camera log to Rec.709 before the grade. |
| `keyer` | chroma: `color`, `tolerance`, `softness`, `spill`; luma: `low`, `high`, `softness`, `invert` | Makes the key colour, or luma outside low..high, transparent. Spill pulls the key colour out of what stays. |
| `mask` | `shape` (rect `x y w h roundness`, ellipse `x y w h`, polygon `points`), `feather`, `expand`, `invert` | Shows the picture only inside the shape. |
| `secondary` | `qualifier` (`hue` [centre, width], `saturation` [low, high], `luma` [low, high], `softness`, `invert`), `window` (a mask), and the clip grade keys | Grades only the qualified colours inside the window. |
| `denoise` | `amount` | Edge-preserving smoothing over a 5x5 neighbourhood. |
| `sharpen` | `amount`, `radius` | Unsharp mask. |
| `directionalBlur` | `amount`, `angle` | Streaks the picture along an angle. |
| `lensCorrection` | `k1`, `k2` | Removes barrel (negative k1) or pincushion distortion. |
| `cornerPin` | `corners` [[x, y] x4], design px from the frame centre, top-left first, clockwise | Pins the picture's corners with true perspective. |
| `dropShadow` | `color`, `opacity`, `distance`, `angle`, `blur` | Shadow under the picture's visible shape. |
| `stroke` | `color`, `width` | Outline around the visible shape. |
| `glow` | `color`, `radius`, `intensity` | Soft light around the visible shape. |
| `motionBlur` | `shutter` (0.5 is a 180 degree shutter) | Blurs keyframed movement over the shutter time. |
| `deflicker` | `amount` | Evens out frame-to-frame brightness flicker in a video. |
| `shake` | `amount` (design px), `frequency` (changes a second, 8 by default), `rotation` (degrees), `decay` (seconds until it dies away; 0 keeps going), `seed` | Handheld or impact shake on top of the keyframes. Scale the clip up so its edges stay outside the frame. |
| `echo` | `count` (1 to 8), `delay` (seconds), `decay`, `mode` | Draws earlier moments of the layer too. `front` ghosts any picture, `behind` trails a keyed or cut-out subject or text, `lighten` leaves light trails. |
| `posterizeTime` | `fps` | Holds picture and motion between steps. 8 or 12 looks hand-animated. |
| `tilt` | `x`, `y` (degrees, -85 to 85), `perspective` (camera distance in frame heights, 1.5 by default) | Turns the layer in 3D, with its rounded corners, shadow and glow. Not with `cornerPin` or `motionBlur`. |
| `stretch` | `x`, `y` | Width and height factors. A negative value flips: `stretch={{x:1,y:-1}}` turns the picture upside down. |
| `trackMatte` | `item`, `mode` (`alpha` or `luma`), `invert` | Shows the layer only where another item draws. |

## Show a layer through another one

`trackMatte` names the item that gives the shape: a title, a logo, a graphic, or a bright-on-dark clip with `mode:"luma"`. That item keeps its own motion and effects but is not drawn itself. This plays a clip inside a word:

```tsx
<timeline aspect="16:9">
	<track id="fill" kind="video"><clip src="./b.mp4" start={0} end={2} in={0} out={2} muted trackMatte={{item:"word"}} /></track>
	<track id="shape" kind="video"><text id="word" start={0} end={2} textContent="OCEAN" fontSize={300} fontWeight={900} /></track>
	<track id="back" kind="video"><clip src="./a.mp4" start={0} end={2} in={0} out={2} muted /></track>
</timeline>
```

A matte item cannot have a `trackMatte` of its own. If the item is missing, hidden or cannot be a matte, the whole layer shows and verify warns. Splitting either item keeps the matte.

## Blend modes

`blendMode` mixes a layer with what is below it: `normal`, `multiply`, `screen`, `overlay`, `darken`, `lighten`, `color-dodge`, `color-burn`, `add`, `subtract`, `difference`, `exclusion`, `soft-light`, `hard-light`, `linear-light`, `hue`, `saturation`, `color` or `luminosity`.

- Light leaks, sparks, dust and other footage on black: `screen` or `add`.
- Paper, ink and film texture: `multiply`, `overlay` or `soft-light`.
- White text that inverts the picture behind it: `difference`.
- Tint a shot with a colour or another clip: `color`.

## Animate a mask outline

`path` gives a polygon mask new points over time, for an object that wipes across the frame. Every key needs as many points as the shape, at most 12. Points move in straight lines between keys. The `window` of a `secondary` takes a `path` too.

```tsx
<clip src="./b.mp4" start={0} end={2} in={0} out={2} muted mask={{feather:6,
	shape:{type:"polygon",points:[[0,0],[0.1,0],[0,1],[0,1]]},
	path:[{time:0,points:[[0,0],[0.1,0],[0,1],[0,1]]},{time:1,points:[[0,0],[1.1,0],[1,1],[0,1]]}]}} />
```

## Defocus and rack focus

`gaussianBlur` softens a video or image item by a radius in design pixels (up to 50), and it can be keyframed. Pulling it from a large radius to 0 reads as a rack focus into the shot; a steady radius gives an out-of-focus background behind sharp text.

```tsx
<image id="rack" src="./a.png" start={0} end={1} gaussianBlur={0}
	keyframeTracks={[{property:"gaussianBlur",keyframes:[{time:0,value:40},{time:0.6,value:0}]}]} />
```

## Whip-pan between two shots

A whip-pan is a hard cut hidden inside a streak. Keyframe `directionalBlur` and `x` on both sides of the cut: the outgoing shot streaks and slides out over its last 0.15 s, and the incoming shot arrives streaked and settles over its first 0.15 s. Scale both to 1.6 times the scale that makes each picture cover the frame (1.6 itself for a 9:16 picture; an explicit scale of 1 only fits the picture inside the frame), so a 150 design-pixel slide never shows the frame edge. Keyframe times are item seconds. Put a short whoosh centred on the cut (`plastic stock "whoosh" --audio`).

```tsx
<image id="out" src="./a.png" start={0} end={1} transform={{scale:1.6}} directionalBlur={{amount:0,angle:0}}
	keyframeTracks={[{property:"x",keyframes:[{time:0.85,value:0},{time:1,value:-150}]},{property:"directionalBlur",keyframes:[{time:0.85,value:0},{time:1,value:240}]}]} />
<image id="in" src="./b.png" start={1} end={2} transform={{scale:1.6}} directionalBlur={{amount:0,angle:0}}
	keyframeTracks={[{property:"x",keyframes:[{time:0,value:150},{time:0.15,value:0}]},{property:"directionalBlur",keyframes:[{time:0,value:240},{time:0.15,value:0}]}]} />
```

Keep the slide smaller than the picture's overhang past the frame edge, or a dark strip shows at the whip's midpoint. Check the midpoint frames with `look`. Use angle 90 and `y` for a vertical whip.

Shadow, stroke and glow follow the keyed and masked shape, not only the box.
`maskX`, `maskY`, `maskFeather`, `sharpen`, `directionalBlur`,
`glowIntensity` and `shadowOpacity` can be keyframed. `maskX` and `maskY` move
the shape by a fraction of the picture. Each `cornerPin` corner can be keyframed too, as
`cornerTlX`, `cornerTlY`, `cornerTrX`, `cornerTrY`, `cornerBrX`, `cornerBrY`, `cornerBlX` and
`cornerBlY` (design px from the frame centre). Keyframe only the corners that move, so a
sign can lift off along a path and stay in perspective.

```tsx
<clip logInput="apple-log" denoise={{amount:0.4}} sharpen={{amount:0.6,radius:1.5}}
  secondary={{qualifier:{hue:[0,30],saturation:[0.2,1],luma:[0,1],softness:0.1},colorGrade:{saturation:0}}}
  dropShadow={{color:"#000",opacity:0.6,distance:12,angle:135,blur:18}} />
```

## In the editor

Select a video or image clip and open the Clip tab of the Inspector. Below
Stabilize are the Key, Mask, Detail, Style, Distort and Input sections. A
section shows one row while its effects are off.

- Key: pick Off, Chroma or Luma. The key colour row opens the colour picker.
- Mask: pick a rectangle or an ellipse. Centre, width and height are fractions
  of the picture.
- Detail, Style and Distort have one button for each effect: Denoise, Sharpen,
  Directional blur, Deflicker and Face blur; Shadow, Stroke and Glow; Lens
  correction, Corner pin and Motion blur. A button turns the effect on with
  starting values and shows its controls. Click it again to turn it off.
- Input: pick the camera log curve.
- Stabilize also sets the model (Similarity or Perspective) and the rolling
  shutter readout, from 0 to 1.

Each change is one undo step. With more than one clip selected, a change applies
to every selected clip that has that effect. A clip with a pro effect shows an
FX badge on the timeline. Hold the pointer over the badge to see the effects.
Polygon masks, secondary grades and pins show as a line you cannot edit. Change
them in TSX or with the fx set command.

## Limits

- Log input on 8-bit sources bands in smooth gradients, because the curve
  stretches 8-bit code values. Use 10-bit footage for log.
- Highlights above diffuse white clip after a log transform. There is no
  roll-off curve.
- A mask polygon has 3 to 12 points. A larger polygon is refused.
- Filters read their neighbours from the source before the other filters, so
  denoise does not feed sharpen.
- Deflicker analyses each video once and caches the result in the project's
  `.plastic/deflicker` folder. The first frame that needs it waits for the
  analysis.
- Shadow, stroke and glow do not draw outside a corner-pinned picture. With a
  blend mode other than normal, they blend with what is below in that mode, as
  the picture does.
- `cornerPin` and `motionBlur` cannot be used together.
- `keyer`, `logInput`, `dropShadow` and `stroke` do not apply to text items.
  Text has its own shadow and stroke style.

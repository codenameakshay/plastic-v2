# Match the color of a reference

Pick a representative frame with similar lighting. Use an external reference by path so it does not enter the media list. Start with the shot you want to change. A grade on an adjustment layer affects the tracks beneath it over that item's time range.

## Fit a reference grade

The dry run measures the shot and proposes settings without saving. After you apply the grade, compare the same times against the reference.

```sh
plastic look ./demo.plastic --at 4,9,12 --stats --sheet before.jpg
plastic grade ./demo.plastic clip --reference reference.jpg --at 9 --strength 0.5 --dry-run
plastic grade ./demo.plastic clip --reference reference.jpg --at 9 --strength 0.5
plastic look ./demo.plastic --at 4,9,12 --compare --reference reference.jpg --sheet after.jpg
```

Start with exposure and white balance. Then adjust contrast and saturation. Compare matching beats, including faces and highlights, both with and without the grade. A lower reference distance helps check the direction, but does not decide whether the image is right. Check that neighboring shots still cut together.

Use the printed TSX to preserve existing `colorGrade` wheels, curves, and LUTs. Use `plastic docs source` for apply rules and `plastic docs shader` for per-pixel effects.
Read the diagnostics from `source check` before you apply the grade.
Plastic warns about a malformed grade field and applies the valid fields.
The warning also appears in the regenerated `timeline.tsx` header.
For example, an invalid LUT preset does not stop a valid saturation change.
If you give a LUT file path that Plastic cannot read or parse, apply refuses
the timeline edit.

To match a whole section or a graded frame from the same timeline, use the [source matching example](../commands/source.md#match-a-video-or-a-graded-timeline-frame). It fits a timed adjustment and an individual shot in the same edit. A source match writes wheels, a master curve, and saturation. When the shot and reference share color bands, it can also write editable `hueVsSat` and `hueVsHue` curves to adjust those colors separately. For a grayscale or near-gray reference, the fit changes only the master curve and saturation.

## Put a grade on a timed adjustment

A clip grade changes one shot. To apply a look to several clips, put a grade on an adjustment track above those clips. This example reduces saturation only from 1 to 2 seconds. The title above the adjustment keeps its color.

```tsx adjustment.tsx
export default (
  <timeline aspect="16:9">
    <track id="titles"><image id="logo" src="./logo.png" start={0} end={3} /></track>
    <track id="grade" kind="adjustment"><adjustment id="mono" start={1} end={2} colorGrade={{saturation:0}} /></track>
    <track id="picture"><clip id="clip" src="clip.mp4" start={0} end={3} /></track>
  </timeline>
);
```

Use a logo with a transparent background so that the graded picture shows through. Check frames before, during, and after the adjustment.

```sh
plastic source apply ./demo.plastic adjustment.tsx
plastic look ./demo.plastic --at 0.5,1.5,2.5 --compare --out adjustment-frames
```

## Apply a LUT from a file

Set `lut.file` to the path of a `.cube` file. Set `intensity` to 0 for the original color or 1 for the full LUT.
Plastic copies an authored LUT into the project's `luts/` folder. The check reports the planned copy in `would_import_luts`. The apply reports the project-relative path in `imported_luts`.
The TSX header lists the bundle's LUT files. Reuse a listed `luts/…` path in
`lut.file`. Plastic resolves it from the project even if the TSX file is elsewhere.
Source print writes the project-relative path. A valid copy stays even if another error rejects the timeline.

```tsx lut.tsx
export default (
  <timeline aspect="16:9">
    <track id="picture">
      <image id="base" src="./shot.png" start={0} end={1} />
      <image id="graded" src="./shot.png" start={1} end={2} colorGrade={{lut:{file:"./look.cube",intensity:0.5}}} />
    </track>
  </timeline>
);
```

Apply the timeline, then compare the original and graded frames.

```sh
plastic source check ./demo.plastic lut.tsx
plastic source apply ./demo.plastic lut.tsx
plastic look ./demo.plastic --at 0.5,1.5 --width 160 --sheet lut-review.png
```

## Move an edit with its LUT

After you apply the file LUT example, print the canonical source. Move the whole `.plastic` folder, including its `luts/` directory, to `./moved.plastic`. Keep `timeline.tsx` outside the moved folder. In `timeline.tsx`, change the LUT's `intensity` from `0.5` to `1` before checking and applying it again.

```sh
plastic source print ./demo.plastic --tsx > timeline.tsx
plastic source check ./moved.plastic timeline.tsx
plastic source apply ./moved.plastic timeline.tsx
plastic look ./moved.plastic --at 0.5,1.5 --width 160 --out moved-frames
```

You do not need the external `look.cube` file. The moved project reads its own copy. The graded frame now shows the full effect, and the ungraded frame stays the same.

## Read the grading fields

Wheels control shadows (`lift`), midtones (`gamma`), highlights (`gain`), or the whole range (`offset`). Use `y` for brightness and `r`, `g`, or `b` for a tint. Start with small values in the range −1 to 1.

Tone curves map input to output. Use `master` for all channels, or use `red`, `green`, and `blue` separately. Each point is an `[input, output]` pair from 0 to 1. Unset endpoints keep black at 0 and white at 1.

Keyed curves change part of the range. The second value is an offset from −1 to 1. A value of 0 leaves that part unchanged. `hueVsSat`, `hueVsHue`, and `hueVsLum` select by hue from red (0), through green (0.33) and blue (0.67), back to red (1). `lumVsSat` selects by brightness. Anchor a narrow change with zero on each side.

`saturation` is 1 for the original color and 0 for monochrome. A LUT is a table that remaps colors. Use `stage:"input"` for a conversion before the wheels and curves. The default `look` stage remaps the result after saturation. Set `intensity` between 0 and 1 to blend the LUT.

Provide a 16:9 still named `swatches.png` with dark and light grays and patches of green and orange. For this exercise, use a test `invert.cube` that inverts each RGB channel. Save the source as `fields.tsx`.

```tsx fields.tsx
<timeline aspect="16:9"><track id="picture">
  <image id="base" src="./swatches.png" start={0} end={1} />
  <image id="wheel" src="./swatches.png" start={1} end={2} colorGrade={{wheels:{gain:{r:0.2}}}} />
  <image id="curve" src="./swatches.png" start={2} end={3} colorGrade={{curves:{master:[[0,0.08],[1,0.90]],blue:[[0.5,0.6]]}}} />
  <image id="key" src="./swatches.png" start={3} end={4} colorGrade={{curves:{hueVsSat:[[0.08,0],[0.25,0],[0.33,-0.8],[0.42,0]]}}} />
  <image id="mono" src="./swatches.png" start={4} end={5} colorGrade={{saturation:0}} />
  <image id="input" src="./swatches.png" start={5} end={6} colorGrade={{wheels:{gain:{r:0.2}},lut:{file:"./invert.cube",stage:"input"}}} />
  <image id="look" src="./swatches.png" start={6} end={7} colorGrade={{wheels:{gain:{r:0.2}},lut:{file:"./invert.cube"}}} />
  <image id="hue" src="./swatches.png" start={7} end={8} colorGrade={{curves:{hueVsHue:[[0.08,0],[0.25,0],[0.33,0.2],[0.42,0]]}}} />
  <image id="hue-luma" src="./swatches.png" start={8} end={9} colorGrade={{curves:{hueVsLum:[[0.08,0],[0.25,0],[0.33,0.8],[0.42,0]]}}} />
  <image id="luma-sat" src="./swatches.png" start={9} end={10} colorGrade={{curves:{lumVsSat:[[0,0],[0.15,0],[0.25,-0.8],[0.4,0],[1,0]]}}} />
  <image id="offset" src="./swatches.png" start={10} end={11} colorGrade={{wheels:{offset:{y:0.2}}}} />
  <image id="lift" src="./swatches.png" start={11} end={12} colorGrade={{wheels:{lift:{r:0.2}}}} />
  <image id="gamma" src="./swatches.png" start={12} end={13} colorGrade={{wheels:{gamma:{g:0.2}}}} />
  <image id="red-green" src="./swatches.png" start={13} end={14} colorGrade={{curves:{red:[[0.5,0.65]],green:[[0.5,0.35]]}}} />
</track></timeline>
```

```sh
plastic source check ./demo.plastic fields.tsx
plastic source apply ./demo.plastic fields.tsx
plastic look ./demo.plastic --range 0.5,13.5 --every 1 --compare --width 160 --out field-frames --sheet field-review.png
```

Compare each frame to the first one. The wheel adds red. The curves raise the dark grays and lower the light grays. The keyed curve mutes green while leaving orange alone. The input and look examples put red on opposite sides of neutral.

The remaining frames shift green toward cyan, brighten green, mute darker colors, and lift the whole range. The last three isolate red lift in the shadows, green gamma in the midtones, and separate red and green tone curves.

## Try a grading recipe

Use these recipes as starting points. Change the existing grade in place. Measure the same frames before and after. If the recipe clips detail or changes a color the viewer needs to recognize, reduce it.

Use the same `swatches.png`. Save the following source as `recipes.tsx`. The samples share one source, so each comparison isolates a grade.

```tsx recipes.tsx
<timeline aspect="16:9"><track id="picture">
  <image id="base" src="./swatches.png" start={0} end={1} />
  <image id="warmer" src="./swatches.png" start={1} end={2} colorGrade={{wheels:{gain:{r:0.04,b:-0.04},gamma:{r:0.02,b:-0.02}}}} />
  <image id="cooler" src="./swatches.png" start={2} end={3} colorGrade={{wheels:{gain:{r:-0.03,b:0.04},lift:{b:0.03}}}} />
  <image id="brighter" src="./swatches.png" start={3} end={4} colorGrade={{wheels:{gamma:{y:0.15}}}} />
  <image id="darker" src="./swatches.png" start={4} end={5} colorGrade={{wheels:{gamma:{y:-0.12}}}} />
  <image id="contrast" src="./swatches.png" start={5} end={6} colorGrade={{curves:{master:[[0.25,0.2],[0.75,0.8]]}}} />
  <image id="faded" src="./swatches.png" start={6} end={7} colorGrade={{curves:{master:[[0,0.05],[0.25,0.27],[0.75,0.76],[1,0.95]]},saturation:0.9}} />
  <image id="moody" src="./swatches.png" start={7} end={8} colorGrade={{wheels:{gamma:{y:-0.1},lift:{b:0.04}},curves:{master:[[0.25,0.2],[0.75,0.8]]},saturation:0.85}} />
  <image id="golden-hour" src="./swatches.png" start={8} end={9} colorGrade={{wheels:{gain:{r:0.08,g:0.03,b:-0.08},gamma:{r:0.03,b:-0.03}},saturation:1.08}} />
  <image id="teal-orange" src="./swatches.png" start={9} end={10} colorGrade={{wheels:{lift:{g:0.02,b:0.08},gain:{r:0.06,b:-0.05}},curves:{hueVsHue:[[0.25,0],[0.33,0.1],[0.45,0]]}}} />
  <image id="bleach" src="./swatches.png" start={10} end={11} colorGrade={{saturation:0.55,curves:{master:[[0.2,0.13],[0.8,0.87]]}}} />
  <image id="vivid" src="./swatches.png" start={11} end={12} colorGrade={{saturation:1.15}} />
  <image id="muted" src="./swatches.png" start={12} end={13} colorGrade={{saturation:0.8}} />
  <image id="mono" src="./swatches.png" start={13} end={14} colorGrade={{saturation:0,curves:{master:[[0.25,0.2],[0.75,0.8]]}}} />
  <image id="night" src="./swatches.png" start={14} end={15} colorGrade={{wheels:{gamma:{y:-0.45,r:-0.12,g:-0.04,b:0.15},lift:{b:0.08},gain:{r:-0.2,b:0.08}},curves:{master:[[0.5,0.28],[1,0.6]]},saturation:0.3}} />
  <image id="film" src="./swatches.png" start={15} end={16} colorGrade={{lut:{preset:"faded-film",intensity:0.8}}} />
</track></timeline>
```

```sh
plastic source apply ./demo.plastic recipes.tsx
plastic look ./demo.plastic --range 0.5,15.5 --every 1 --compare --width 160 --out recipe-frames --sheet recipe-review.png
```

Check the gray patches for brightness and cast. The contrast recipe spreads the darker and lighter patches apart. The faded recipe lifts black and dims white. For muted color or bleach bypass, check that the colors move toward gray. In the day-for-night sample, check that the gray midtones get darker and cooler.

## Correct a cool cast on one shot

Use `look --stats` to compare the cast of neighboring shots. Underwater footage often has blue-green midtones and lifted blacks. Keep the water a little cool. Start with a small red increase and, if the blacks look hazy, lower their curve. Leave an uncast shot alone.

This example starts with two tinted frames from the same shot and one normal frame. Save the complete edit as `cast.tsx`. Supply a cool `underwater.png` and a neutral `shore.png`.

```tsx cast.tsx
<timeline aspect="16:9"><track id="picture">
  <image id="water" src="./underwater.png" start={0} end={2} />
  <image id="shore" src="./shore.png" start={2} end={3} />
</track></timeline>
```

Apply the edit and measure the three times. Add this attribute to the `water` image in `cast.tsx`. Keep the other image unchanged.

```tsx cast-grade.tsx
colorGrade={{wheels:{gain:{r:0.14,b:-0.03},gamma:{r:0.14,g:-0.02}},curves:{master:[[0.04,0],[0.5,0.48],[1,1]]}}}
```

```sh
plastic source apply ./demo.plastic cast.tsx
plastic look ./demo.plastic --at 0.5,1.5,2.5 --stats --width 160 --out cast-before
plastic source apply ./demo.plastic cast.tsx
plastic look ./demo.plastic --at 0.5,1.5,2.5 --stats --compare --width 160 --out cast-after --sheet cast-review.png
```

Make the edit after the first `look`. Compare both times from the tinted shot against the original. Stop before red overtakes blue in the midtones. Check that the normal shot did not change.

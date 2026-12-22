# Carry an object between beats

Read [editing principles](editing-principles.md), then [design taste](design-taste.md) and its linked bundled design skills before making a graphic.

Use one `<code>` item when the same objects need to move across several beats. For this example, a dot becomes the anchor for a label. The dot remains on screen during the transition.

Save the graphic as `anchor.tsx`.

```tsx anchor.tsx
export default function Graphic({ time, width, height }) {
	const u = Math.max(0, Math.min(1, (time - 0.6) / 0.8));
	const step = u * u * (3 - 2 * u);
	const x = width * (0.52 - 0.22 * step);
	return (
		<div style={{ position: "relative", width, height, color: "#f9f9f5", fontFamily: "Inter, sans-serif" }}>
			<div style={{
				position: "absolute", top: "48%", left: x, width: height * 0.035, height: height * 0.035,
				borderRadius: "50%", background: "#8de2c0",
			}} />
			<div style={{
				position: "absolute", top: "46%", left: x + height * 0.07, opacity: step,
				fontSize: height * 0.07, fontWeight: 500,
			}}>Start here</div>
		</div>
	);
}
```

## Place and inspect the graphic

Start with an edit that has three seconds of footage under the graphic.

Render a contact sheet with the `--sheet` option of [code check](../commands/code.md). Review hierarchy, single accent, contrast, density, and motion purpose. Revise once and make sure that the revised sheet reads well before placing the graphic.

```sh
plastic code check anchor.tsx --duration 3 --width 160 --height 90 --out anchor-check --sheet anchor.png
plastic graphic ./edit.plastic anchor.tsx --at 0 --duration 3
plastic look ./edit.plastic --range 0.5,1.5 --every 0.25 --width 160 --out anchor-review --sheet anchor-edit.png
```

The mint dot moves left and never vanishes. The title comes in beside it. The same footage stays visible around the graphic.

For a fixed background, a plain JSX graphic can use just `width` and `height`.
When Plastic can prove that the pixels do not change with time, it reuses one
render in export, preview, and `look`. Timeline keyframes still apply on every
frame. Plastic renders each frame separately if it cannot prove that the
graphic is static, or if the graphic depends on assets.

If the underlying footage is bright, choose a title color with more contrast or add a local backing shape.

## Add motion blur to fast moves

Real footage blurs along the direction of travel, because the shutter stays open while things move. A fast graphic that is sharp in every frame looks fake next to it. Use `MotionBlur` from `plastic/motion` for whip pans, flying or falling layers, and text exits.

`MotionBlur` draws the scene at several times inside one frame's shutter and averages them. The smear follows the real motion, with no spread in other directions. It also works on transparent graphics over video.

```tsx
import { MotionBlur } from "plastic/motion";

export default function Graphic({ time, width, height }) {
	const fly = (t) => {
		const p = Math.min(1, t / 0.4);
		const eased = 1 - Math.pow(1 - p, 3);
		return (
			<div style={{
				position: "absolute", top: "40%", left: -width * 0.2 + width * 0.6 * eased,
				width: width * 0.2, height: width * 0.2, borderRadius: 24, background: "#8de2c0",
			}} />
		);
	};
	return (
		<div style={{ width, height, position: "relative" }}>
			<MotionBlur time={time} render={fly} />
		</div>
	);
}
```

- `render` is a function of time. Compute the position from the `t` it gets, not from the outer `time`.
- Use `shutter={180}` (the default). Pick `samples` from how far the layer moves in one frame: the copies must overlap, or the smear shows as separate ghost copies. With a 180° shutter the smear is half the distance moved in a frame, so use about one sample for every 8 px the layer moves in a frame (copies 4 px apart). A slow drift needs 6 to 8, a fast text exit 16 to 24, and a whip pan 32 to 64. The limit is 64. Look at a frame in the middle of the move: if you can count copies, raise `samples`.
- Set `fps` to the export frame rate if it is not 30. The blur spans `shutter / 360 / fps` seconds, centered on the frame time, so the sharp pose does not shift.
- Blur only what moves. Wrap the moving layer, not the whole frame, when the background is still. `MotionBlur` fills its positioned parent.
- Each sample draws the layer again as its own layer the size of the wrapped element. Eight samples cost about eight times the drawing work and memory. Keep the wrapped element no larger than the frame: zoom a scene with a transform on a frame-sized wrapper, not by drawing it at 4000 px. A full-frame scene with 64 samples can take minutes per frame to export.
- `shutter={0}` draws one sharp frame.
- Do not fake motion blur with `filter: blur()`. It blurs in every direction and pops on and off.

## Write handwriting on

Use `WriteOn` from `plastic/motion` to make handwriting appear as if a pen writes it. It shows real text through a soft mask that moves left to right. The edge of the mask leans like cursive (12° by default), so tall loops fade in and are not cut. `writeOnPen` tells you where the edge is, so a pen image can stay on the ink.

```tsx
import { WriteOn, writeOnPen } from "plastic/motion";

export default function Graphic({ time, width, height, assets }) {
	const line = {
		time, text: "Simti si likhai", start: 7.4, end: 9.4,
		style: { position: "absolute", left: 120, top: 200, fontFamily: "Marck Script", fontSize: 64, color: "#2b2723" },
	};
	const pen = writeOnPen(line);
	// The pen image is 160 x 160 and its nib is at (12, 148). Put the nib on (pen.x, pen.y).
	return (
		<div style={{ position: "relative", width, height }}>
			<WriteOn {...line} />
			<img src={assets.pen.url} style={{
				position: "absolute", width: 160, height: 160, opacity: pen.writing ? 1 : 0,
				left: 120 + pen.x - 12, top: 200 + pen.y - 148, transformOrigin: "12px 148px",
			}} />
		</div>
	);
}
```

- `writeOnPen` returns `{ x, y, angle, progress, writing }`. `x` and `y` are in the `WriteOn` box. Add the box `left` and `top` to get a position on the frame. `y` is on the baseline of the line being written. `progress` goes from 0 to 1. `writing` is false before `start`, after `end`, and while the pen is lifted between words.
- Pass the same `text`, `start`, `end`, `style`, `words`, `lineHeight`, `slant`, and `feather` to both. Build them once, as in the example.
- The nib offset is the point of the pen image that touches the paper, in image pixels. Subtract it from `pen.x` and `pen.y`, so the nib sits on the ink. Set `transformOrigin` to the nib if you also rotate the image.
- Time is spread over the glyphs by their width, with a quick hop over each space. To sync with a song, pass `words={[{ start: 7.4, end: 8.0 }, ...]}`, one entry per word, in reading order. A word does not show before its `start`. Set `end` to the end of the last word.
- Use `\n` in `text` for more lines. A line is finished before the next one starts. Set `lineHeight` if you need it.
- Place the box with `left`, `top`, or `transform` in `style`. Do not use `margin` or `padding`. Text is left aligned.
- Pick a joined cursive font for joined handwriting. See `plastic docs fonts`. Set `slant` to 0 for upright fonts.
- Before `start` nothing shows. Add `hold` to show the whole text instead. After `end` the plain text shows.
- Do not cut letters with a hard clip wipe, such as one `clip-path` or `overflow: hidden` box that grows. It slices tall loops and looks mechanical.

## Use headlines, a shared accent, and a data baseline

Use sentence case. Put the change of subject in the headline. Skip labels that repeat it. If the viewer needs a progress marker, put one in a fixed place.

Pick one accent from the footage or brand. Sample a solid part of the footage, such as a teal patch on a jacket. This example uses `#8de2c0` for that patch and the chart bars. Do not use orange or purple without a reason in the brief.

Use size and spacing to separate the headline from the chart label. Skip decorative underlines. Use a line or a grid only if the viewer needs it to read data. Keep the chart baseline because it marks zero.

Use Inter at weight 500 in the code graphic. Put the Manrope headline on a separate text track above the graphic at weight 500. Avoid Instrument Serif and heavy Inter (weight 700 or above).

Use an empty 1920×1080 project. Save this complete edit as `chart-edit.tsx`. Provide one 16:9 still named `chart-shot.png` as the background.

```jsx chart-edit.tsx
<timeline aspect="16:9">
  <track id="headlines" name="Headlines">
    <text id="start" start={0} end={1} textContent="Start here" fontFamily="Manrope" fontWeight={500} fontSize={104} color="#f9f9f5" transform={{y:-250}} />
    <text id="next" start={1} end={2} textContent="Now it grows" fontFamily="Manrope" fontWeight={500} fontSize={104} color="#f9f9f5" transform={{y:-250}} />
  </track>
  <track id="graphics" name="Chart" />
  <track id="picture"><image src="./chart-shot.png" start={0} end={2} /></track>
</timeline>
```

Save the chart graphic as `count.tsx`.

```tsx count.tsx
export default function Graphic({ time, width, height }) {
  const bar = 8 + 12 * time;
  return (
    <svg width={width} height={height} viewBox="0 0 160 90">
      <text x={28} y={73} fill="#f9f9f5" style={{fontFamily:"Inter, sans-serif",fontWeight:500,fontSize:8}}>Count</text>
      <rect x={77} y={76 - bar} width={8} height={bar} fill="#8de2c0" />
      <line x1={66} x2={120} y1={76} y2={76} stroke="#f9f9f5" />
    </svg>
  );
}
```

```sh
plastic source apply ./edit.plastic chart-edit.tsx
plastic code check count.tsx --duration 2 --width 160 --height 90 --out count-check --sheet count.png
plastic graphic ./edit.plastic count.tsx --track graphics --at 0 --duration 2
plastic look ./edit.plastic --range 0.5,1.5 --every 0.25 --width 160 --out count-review --sheet count-edit.png
```

The headline changes in place. The bar grows from the same baseline. The footage stays visible between those two groups.

Keep text large enough to read at the delivery size. If the item is a spoken caption, use `plastic captions ./edit.plastic --preset classic` to derive its timing from the saved transcript. Use custom graphics for words that need distinct motion or layout.

For two live sources, use a [Layout track](../commands/source.md#camera-and-screen-layouts). Its preset switches and zooms stay editable in the timeline and do not require a code graphic.

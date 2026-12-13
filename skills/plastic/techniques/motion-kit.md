# Make visual explainers with the motion kit

Use `plastic/motion` when the viewer needs to follow an object through a change. Draw a curve before tracing its slope. Move a term across an equals sign or show which lines changed in a code edit. For a static overlay or a title that only fades or slides, use [plain TSX](motion-graphics.md).

Read [design taste](design-taste.md) before choosing a layout. Open the relevant bundled skills it links to under the installed Plastic skill's [design directory](../design/SOURCES.md).

## Start with a template

For new graphics, choose a `-v2` ID at the top of the list. The unsuffixed IDs in step 1 are for graphics that must match the original design.

1. Run `plastic motion list` for template names, parameter schemas, and default durations. Use `code-walkthrough` or `code-diff` for code. Use `function-plot` for a function graph or `bar-race` for changes in rank. Use `equation-derivation` for math or `explainer-title` for an opening card.
2. Review the candidate before placing it. For charts, run the [bundled palette validator](design-taste.md#check-the-chart-palette) on the data-mark colors. Render a contact sheet with the `--sheet` option of [code check](../commands/code.md). Review hierarchy, single accent, contrast, density, and motion purpose. Revise once and render the revised sheet. For a stock template, make and review the candidate in a scratch project first.
3. Place the reviewed graphic in the edit. The command below places a five-second plot at timeline second 4 on the Graphics track. If no track has the ID `graphics`, Plastic adds one at the top. Over MCP, call `list_motion_templates` first. Then call `create_motion_graphic` with `project` and `template`. Pass `params` to override defaults. The `at`, `duration`, and `track` arguments are also optional.
4. Select the graphic and edit its template parameters in the **Clip** inspector. For list parameters, enter JSON. Apply the change and preview the result. Replacing the generated TSX by hand removes the template fields.

```sh
plastic motion list
plastic motion new function-plot-v2 ./demo.plastic --at 4 --param 'expression=x^2' \
	--param 'domain=[-2,2]' --param 'range=[0,5]' --param 'tangentPoint=1'
plastic look ./demo.plastic --at 5,7,8.5 --width 960
```

Use the [motion template reference](../commands/motion.md) for parameter formats and placement options. Write custom TSX when a template cannot express the sequence or layout you need.

## Use the editorial tokens

`Scene.editorial` adds new versions of `Axes`, `BarChart`, `LineChart`, and `AreaChart`. Use those for new charts. Insert `{Scene.editorial.render({ scene, time, width, height })}` in the SVG to use its text face. Unsuffixed templates and the original `plastic/motion` exports remain available for saved graphics. The basic examples below isolate those reusable animation primitives.

`Scene.editorial.frame(width, height)` returns a 1920-wide landscape or 1080-wide portrait drawing space, its safe rectangle, and the type roles. At 1080 × 1920 it reserves 60 px on each side and 18% above and below. Start the title in the top safe lane. The portrait type floor is 76 px for titles, 46 px for body and labels, 45 px for code, and 44 px for ticks. `Scene.editorial.text` wraps at those sizes. Use `Tex` for math.

Use Inter Regular or Semibold for labels and JetBrains Mono for source code. `Scene.editorial.integer` rounds and groups counts; `decimal` allows one fractional place for measurements. Both use stable tabular digits in the stock styles. Use `Scene.editorial.palette.accent` for the focal mark and `muted` for peer marks. Put a readable neutral plate under text when footage is unpredictable.

`Scene.editorial.cue(time, duration)` gives a 420 ms ease-out and a 300 ms ease-in exit for normal-length clips. Offset a meaningful second reveal by `Scene.editorial.timing.stagger` (90 ms); leave the hold still. Reserve space for a camera slot rather than letting the subject fight the title or chart.

## Build a timeline you can seek

Build `timeline(t => { … })` inside the graphic's default function. Derive each frame from the supplied inputs. Plastic can render frames out of order. Do not use timers, CSS animations, or state from earlier frames. `Scene` samples the timeline at `time`, in seconds within the source graphic. `scene.duration` gives the total length in seconds, including waits.

- `t.play(animation, seconds, { ease })` schedules a change and advances the playhead. `t.wait(seconds)` holds the current pose. Add objects with `t.add` only if they belong in the initial pose.
- `step(animation, seconds, { ease })` gives a cue its own duration and easing. `seq` runs cues in order. `stagger(delay, ...cues)` offsets successive starts by `delay` seconds. `parallel` starts cues together.
- Use `linear` for a steady rate, `outCubic` for an entrance that settles, and `inOutCubic` for a move that starts and stops gently. Put easing on each `step` inside a group. Passing a duration to `t.play(group, seconds)` scales the group's timing.

Save each TSX block under the filename shown. Pass the listed duration to both `code check` and `graphic`. See [Check and place a graphic](../commands/code.md#check-and-place-a-graphic). If the stills are missing in an installed copy, open the [guide in the repository](https://github.com/codenameakshay/plastic-v2/blob/main/skills/plastic/techniques/motion-kit.md).

The two labels start a fraction of a second apart. The arrow starts after both labels settle. Save `timeline.tsx` for a 2.5-second clip.

```tsx timeline.tsx
import { Arrow, Create, FadeIn, Scene, Text, seq, stagger, step, timeline } from "plastic/motion";

export default function Graphic({ time, width, height }) {
	const input = Text({ x: 235, y: 270, text: "Input", size: 46 });
	const output = Text({ x: 725, y: 270, text: "Output", size: 46 });
	const arrow = Arrow({ x: 360, y: 270, dx: 240, dy: 0, head: 22,
		stroke: "#82e2c4", strokeWidth: 5 });
	const entrance = label => step(FadeIn(label, { shift: [0, 16] }), 0.5, { ease: "outCubic" });
	const scene = timeline(t => {
		t.play(seq(stagger(0.2, entrance(input), entrance(output)), step(Create(arrow), 0.6)));
		t.wait(1.2);
	});
	return <svg width={width} height={height} viewBox="0 0 960 540">
		<rect width="960" height="540" fill="#101722" />
		<Scene scene={scene} time={time} width={960} height={540} />
	</svg>;
}
```

![Input and Output labels with a mint arrow drawn between them](motion-kit/timeline.png)

## Reveal and edit code

Use `code-walkthrough-v2` or `code-diff-v2` for new code graphics. Set `language` so the template can highlight the source: pink keywords, lilac functions and methods, blue types and names, lime strings, orange numbers and constants, and muted teal comments. These extra hues are for syntax inside the code panel; keep the surrounding graphic on its single accent. Diff rows keep the same syntax ink; a warm fill and `+` identify additions, and a cool fill and `−` identify deletions. Changed rows clear before their replacements appear; unchanged lines stay pinned. Check both diff holds at 390 px portrait width. Every ink and gutter mark must clear 4.5:1 on the panel and both diff fills.

For custom timeline choreography, make a target with `codeBlock` and draw it with `<CodeBlock>` inside your SVG. This primitive keeps its original themes. `TypeOn` reveals characters or whole lines. `Focus` dims everything except the selected 1-based lines. Pass `[]` to clear the focus. `MorphCode` moves matching syntax tokens and fades the ones that change. Keep the original block as the target for each cue, even after a morph.

Save `code-diff.tsx` for a 5-second clip. The original call appears twice. The morph adds a variable so the second version calls `measure()` only once.

```tsx code-diff.tsx
import { CodeBlock, codeBlock, Focus, MorphCode, TypeOn, timeline } from "plastic/motion";

export default function Graphic({ time, width, height }) {
	const before = codeBlock("const first = measure();\nconst second = measure();\nreport(first, second);", {
		x: 96, y: 178, width: 768, fontSize: 27, padding: 28, visibleLines: 4, lineNumbers: true,
	});
	const after = "const reading = measure();\nreport(reading, reading);";
	const scene = timeline(t => {
		t.play(TypeOn(before, { by: "line" }), 0.9);
		t.play(Focus(before, [2]), 0.3);
		t.wait(0.7);
		t.play(Focus(before, []), 0.2);
		t.play(MorphCode(before, after), 1, { ease: "inOutCubic" });
		t.wait(1.9);
	});
	return <svg width={width} height={height} viewBox="0 0 960 540" fontFamily="Inter, sans-serif">
		<rect width="960" height="540" fill="#101722" />
		<text x="96" y="122" fontSize="43" fill="#f6f1e7">Reuse one reading</text>
		<CodeBlock block={before} scene={scene} time={time} />
	</svg>;
}
```

![The finished code diff, with one measurement reused in both arguments](motion-kit/code.png)

Keep lines short. The block does not wrap, and `width` is a minimum. Set `visibleLines` to hold the panel height across a diff.

## Draw plots and compare data

Give `Axes` the data ranges and an SVG rectangle. Pass a pure function and the axes to `Plot`. `Create(plot)` draws the curve from left to right. To show how the slope changes, move a `CurveDot` and a `TangentLine` along the same plot with matching `MoveAlongPath` cues.

Save `plot.tsx` for a 5-second clip. It draws the parabola before the dot starts moving.

```tsx plot.tsx
import { Axes, Create, CurveDot, FadeIn, MoveAlongPath, Plot, Scene, TangentLine,
	parallel, timeline } from "plastic/motion";

export default function Graphic({ time, width, height }) {
	const axes = Axes({ x: 152, y: 144, width: 656, height: 302,
		xRange: [-2, 2], yRange: [0, 4.5], xTicks: [-2, -1, 0, 1, 2], yTicks: [1, 2, 3, 4],
		grid: true, gridStroke: "#2f4255", stroke: "#aebdd0", labelSize: 17 });
	const plot = Plot(x => x * x, { axes, stroke: "#82e2c4", strokeWidth: 4 });
	const dot = CurveDot(plot, { x: -1.2, r: 7, fill: "#ffc985" });
	const tangent = TangentLine(plot, { x: -1.2, length: 170, stroke: "#ffc985", strokeWidth: 3 });
	const scene = timeline(t => {
		t.play(Create(axes), 0.5);
		t.play(Create(plot), 1, { ease: "smooth" });
		t.play(parallel(FadeIn(tangent), FadeIn(dot)), 0.35);
		t.play(parallel(MoveAlongPath(tangent, plot, { to: 1.2 }),
			MoveAlongPath(dot, plot, { to: 1.2 })), 1.8);
		t.wait(1.35);
	});
	return <svg width={width} height={height} viewBox="0 0 960 540" fontFamily="Inter, sans-serif">
		<rect width="960" height="540" fill="#101722" />
		<text x="96" y="101" fontSize="43" fill="#f6f1e7">Follow the slope of y = x²</text>
		<Scene scene={scene} time={time} width={960} height={540} />
	</svg>;
}
```

![Parabola with an amber dot and tangent on its rising side](motion-kit/graphs.png)

For discrete data, use `LineChart`, `BarChart`, or `AreaChart`. Animate new values with `ChartTo` and keep the number of values fixed. Set `xTicks: 0` if you supply category labels. Use `BarRace` when changes in rank matter. Give each row a unique label, keep the same labels at every step, and choose a fixed `max` for the whole comparison.

Use `Scene.palette` and `Scene.type` for neutral surfaces and readable text. For `BarChart` or `BarRace`, pass `emphasis` as a zero-based index or an exact label. Pass the accent from your footage as `fill`. Only the named bar uses it. Use `valueLabels: true` on `BarChart` to label the values directly and hide its grid. `BarRace` always labels values directly. The `bar-race` template accepts the same emphasis as a JSON parameter.

Add the axes before playing `Create(chart)` on an editorial line or area chart. The trace draws its real values over 600 ms. The peak dot and exact value follow 90 ms later. The area chart uses a 14% accent fill and masks gridlines inside the area. Editorial bars grow in order, and the values appear after their marks. Use `Scene.editorial.barRows` for horizontal bars with adjacent values. The v2 bar race changes rank, values, and snapshot label on the same frame. Direction badges mark changes for 450 ms.

For portrait axes, pass `edgeLabels: true`, tick arrays from `Scene.editorial.ticks(range)`, and `formatTick: Scene.editorial.decimal`. Keep the axis-title lanes clear above and below the plot. Use `Scene.editorial.plotAnnotations` for a solid tangent and a dashed secant with open endpoints. Check their direct labels in grayscale.

Save `ranks.tsx` for a 4-second clip. Both views use the same values. The chart on the left keeps category positions fixed. The bar race on the right changes their order.

```tsx ranks.tsx
import { Axes, BarChart, BarRace, ChartTo, Scene, parallel, timeline } from "plastic/motion";

export default function Graphic({ time, width, height }) {
	const { palette: color, type } = Scene;
	const labels = ["North", "South", "West"];
	const start = [72, 48, 30], next = [76, 52, 94];
	const rows = values => labels.map((label, i) => ({ label, value: values[i] }));
	const axes = Axes({ x: 86, y: 172, width: 340, height: 240,
		xRange: [0, 3], yRange: [0, 100], xTicks: 0, yTicks: 0 });
	const chart = BarChart({ axes, labels, values: start, emphasis: "West", valueLabels: true });
	const race = BarRace({ data: rows(start), max: 100, x: 605, y: 172,
		width: 244, height: 240, emphasis: "West" });
	const scene = timeline(t => {
		t.add(...axes.shapes, ...chart.shapes, ...race.shapes);
		t.wait(1);
		t.play(parallel(ChartTo(chart, next, { ease: "smooth" }),
			ChartTo(race, rows(next), { ease: "smooth" })), 1.5);
		t.wait(1.5);
	});
	return <svg width={width} height={height} viewBox="0 0 960 540" fontFamily={type.family}>
		<rect width="960" height="540" fill={color.canvas} />
		<g fill={color.ink} fontSize={type.title} fontWeight={type.strong}>
			<text x="86" y="109">Fixed order</text>
			<text x="533" y="109">Ranked by value</text>
		</g>
		<Scene scene={scene} time={time} width={960} height={540} />
	</svg>;
}
```

## Move terms between equations

Pass LaTeX without `$` delimiters to `Tex`. Use `String.raw` when the source contains backslashes. `Write` draws and fills the glyphs. `TransformMatchingTex` moves matched terms and fades unmatched glyphs. To move a term as one group, wrap it in `{{...}}` in both equations. Use the original equation as the target for later cues.

Save `equation.tsx` for a 4.8-second clip. Let the viewer read the first equation before you move the `3` to the other side.

```tsx equation.tsx
import { Scene, Tex, TransformMatchingTex, Write, timeline } from "plastic/motion";

export default function Graphic({ time, width, height }) {
	const style = { x: 480, y: 285, size: 72, fill: "#f6f1e7" };
	const first = Tex("{{2x}} + {{3}} = {{11}}", style);
	const next = Tex("{{2x}} = {{11}} - {{3}}", { ...style, fill: "#82e2c4" });
	const scene = timeline(t => {
		t.play(Write(first), 1.1);
		t.wait(1);
		t.play(TransformMatchingTex(first, next), 1.2, { ease: "inOutCubic" });
		t.wait(1.5);
	});
	return <svg width={width} height={height} viewBox="0 0 960 540" fontFamily="Inter, sans-serif">
		<rect width="960" height="540" fill="#101722" />
		<text x="96" y="122" fontSize="43" fill="#f6f1e7">Subtract 3 from both sides</text>
		<Scene scene={scene} time={time} width={960} height={540} />
	</svg>;
}
```

![The derived equation, 2x equals 11 minus 3](motion-kit/equations.png)

## Morph shapes and move the camera

Use `Create` to draw a shape's stroke before fading in its fill. Use `Morph` to interpolate one outline into another. Reuse the source object in later cues. A camera's `x` and `y` are the world coordinates at the center of the view. Use `MoveTo(view, [x, y])` to pan at the current zoom. Use `Transform(view, camera({ x, y, scale }))` to pan and zoom together.

Save `shapes.tsx` for a 4.2-second clip. Draw the circle, morph it into a diamond, and then reframe the diamond. The SVG title stays fixed because it sits outside `Scene`.

```tsx shapes.tsx
import { Circle, Create, Line, Morph, Path, Scene, Transform, camera, timeline } from "plastic/motion";

export default function Graphic({ time, width, height }) {
	const view = camera({ x: 480, y: 270, scale: 1 });
	const paint = { stroke: "#82e2c4", strokeWidth: 4, fill: "#193532" };
	const circle = Circle({ ...paint, x: 350, y: 300, r: 82 });
	const diamond = Path({ ...paint, x: 590, y: 300, d: "M0,-94 L94,0 0,94 -94,0 Z" });
	const baseline = Line({ x: 140, y: 429, dx: 700, dy: 0, stroke: "#36465b" });
	const scene = timeline(t => {
		t.add(view, baseline);
		t.play(Create(circle), 0.8);
		t.wait(0.4);
		t.play(Morph(circle, diamond), 1, { ease: "inOutCubic" });
		t.play(Transform(view, camera({ x: 590, y: 254, scale: 1.3 })), 0.8, { ease: "inOutCubic" });
		t.wait(1.2);
	});
	return <svg width={width} height={height} viewBox="0 0 960 540" fontFamily="Inter, sans-serif">
		<rect width="960" height="540" fill="#101722" />
		<Scene scene={scene} time={time} width={960} height={540} />
		<text x="96" y="122" fontSize="43" fill="#f6f1e7">Change the outline, then reframe</text>
	</svg>;
}
```

![A mint diamond centered after the camera pans and zooms](motion-kit/shapes.png)

## Blur fast moves

Wrap a fast layer in `<MotionBlur time={time} render={t => ...} />` to get shutter motion blur along its path. It draws `samples` copies (default 8, 180° shutter) and averages them. See [motion blur](motion-graphics.md#add-motion-blur-to-fast-moves). Never fake it with `filter: blur()`.

Use `<WriteOn time={time} text="..." start={a} end={b} style={...} />` for handwriting that writes itself on, and `writeOnPen(...)` to keep a pen on the ink. See [handwriting](motion-graphics.md#write-handwriting-on). Never cut letters with a hard clip wipe.

## Set the pace and render a review

- Give each beat one job. A beat is one change the viewer needs to notice. Let the code edit land before you highlight its result. If narration explains a step, time the next cue to the end of that thought.
- Start with 0.3 to 0.6 seconds for an entrance, 0.8 to 1.2 seconds for a morph, and 1 to 2 seconds to read the result. Hold longer for a dense derivation. Keep related changes in one graphic so the same objects stay visible between beats.
- At 1920×1080, start at 32 to 40 px for labels and 40 to 56 px for code. Use larger type for the main equation or headline. Shorten the copy before shrinking it. Use one accent for the current idea and keep it consistent when an object moves.

Code graphics use Chromium to draw frames. Complex graphics can take longer than simple overlays. The cost depends on the graphic, the output size, and the number of frames. Sample frames with [look](../commands/look.md) first. To check motion and narration, use [preview](../commands/preview.md) on a short range. Preview writes an MP4 at 720 pixels tall and 30 fps. It can reuse unchanged segments. Inspect text at delivery size before you [export](../commands/export.md). The example exports at 1920×1080 and 60 fps.

```sh
plastic code check timeline.tsx --duration 2.5 --width 960 --height 540 --sheet timeline-review.png
plastic preview ./demo.plastic --from 4 --to 9 --out review.mp4
plastic export ./demo.plastic final.mp4 --size 1920x1080 --fps 60
```

For a complete edit, see the [40-second memoization example](../../../tools/code-render/motion/examples/memoization-demo/README.md). See the [motion API reference](../../../tools/code-render/motion/README.md) for more shapes, easing names, and cue options.

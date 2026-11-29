# Plastic motion

Import `plastic/motion` inside a Plastic code graphic. Build the timeline inside
the default function. Each frame samples the timeline at the supplied time.

```tsx
import { Circle, Text, Create, FadeIn, Scene, timeline } from "plastic/motion";

export default function Graphic({ time, width, height }) {
  const circle = Circle({ x: width / 2, y: height / 2, r: 60, stroke: "#78dce8" });
  const label = Text({ x: width / 2, y: height / 2 + 90, text: "Orbit" });
  const scene = timeline(t => {
    t.play(Create(circle), 1);
    t.wait(0.5);
    t.play(FadeIn(label, { shift: [0, 16] }), 0.6, { ease: "outCubic" });
  });
  return <Scene scene={scene} time={time} width={width} height={height} />;
}
```

Save the example as `orbit.tsx`. Run `plastic code check orbit.tsx --duration 2.1`.

Times and durations are in seconds. Positions and distances use SVG units,
with x increasing to the right and y increasing down. The SVG background is
transparent.

## Timeline

- `t.add(...shapes)` adds shapes to the initial pose. It puts them behind shapes
  introduced by animation. Supply a unique string `id` if you need to look up a
  shape in `scene.at(time).objects`.
- `t.play(animation, seconds = 1, { ease = "linear" })` advances the playhead.
  `t.wait(seconds)` holds the current pose. Durations must be positive and finite.
- `seq(...cues)` plays cues in order. `parallel(...cues)` or `together(...cues)`
  starts them together. `stagger(delay, ...cues)` offsets their starts by
  `delay` seconds. The delay can be zero. Every group needs at least one cue.
  Use `step(animation, seconds, { ease })` for a custom cue.
  Groups can nest. `t.play(group, seconds)` scales the group to that duration.
- `scene.duration` gives the total seconds. For a nonnegative time, `scene.at(time)` returns
  `{ objects, camera }` without drawing. Objects include `visible` and any
  active drawing values, such as `draw`, `fade`, `shift`, `grow`, or `pulse`.
- Easing names are `linear`, `smooth` (smoothstep), and `in`, `out`, or `inOut`
  plus `Quad`, `Cubic`, `Quart`, `Expo`, or `Back` (for example `inOutQuad`).
  The `easings` object also exposes the functions for input in `[0, 1]`.

Animations compose on one object if they change different properties.
Overlapping animations on the same property fail. Reuse the same shape
object for consecutive cues. Pose changes hold after their cue. When `Create`,
`FadeIn`, or `GrowFrom` introduces a shape, it stays hidden until the cue starts.
Use `t.add` only when you want the shape in the initial pose.

## Shapes and animations

All shapes take an object with `x`, `y`, `stroke`, `strokeWidth`, `fill`,
`opacity`, `angle` in degrees, and `scale`. Use CSS colors or `"none"` for
animated paint.

| Shape | Geometry in local coordinates |
| --- | --- |
| `Circle`, `Dot` | Radius `r`. The origin is the center. |
| `Rect` | `width`, `height`, and corner radius `rx`. The origin is the center. |
| `Line`, `Arrow` | From the origin to `[dx, dy]`. Use `head` for the arrowhead length. |
| `Path` | SVG path data `d` relative to the origin. |
| `Text` | String `text`, font `size`, and `weight`. Text uses bundled Inter and centers on the origin. |

| Animation | Effect |
| --- | --- |
| `Create(shape)` | Draws the stroke, then fades in the fill. A fill-only shape fades in. Text outlines reveal from left to right. |
| `FadeIn(shape, { shift: [dx, dy] })`, `FadeOut(shape, { shift: [dx, dy] })` | Fades in from or out toward a position offset. The offset is optional. |
| `GrowFrom(shape, pointOrEdge)` | Grows from a local `[x, y]` or an edge: `"left"`, `"right"`, `"top"`, `"bottom"`. Defaults to the origin. For a Path or Text edge, supply `bounds: [left, top, right, bottom]` to the shape. |
| `Indicate(shape, { scale, color })` | Pulses size and color, then restores both. |
| `MoveTo(shape, [x, y])`, `Rotate(shape, degrees)` | Moves the origin or adds an angle around it. |
| `Transform(shape, destination)` | Keeps the source identity and tweens geometry and paint. Different geometric kinds morph as SVG paths. Between two `Path` or two `Text` objects, the data swaps at the end. |

Use `camera({ x, y, scale })` to set the world position at the center of the
viewport and its zoom. Use `MoveTo(view, [x, y])` to pan or
`Transform(view, camera({ x, y, scale }))` to pan and zoom together.
`Scene` applies the view to all objects with one SVG transform.
Without a camera, the top-left of the viewport is `[0, 0]`.

## Equations

Use `Tex(latex, options)` to add an equation to `Scene`. The center is `x, y`.
Set `size` to the em size in SVG units (48 by default) and `fill` to the ink color.
Pass `display: false` for inline math layout. Use `String.raw` to keep LaTeX backslashes.

MathJax turns LaTeX into SVG paths from bundled glyph outlines. `Tex` caches
layout by equation input: the source, display mode, and set of isolation strings.
Position, size, and paint do not affect this cache. `Tex` needs no web font
or network access. It supports base LaTeX and AMS math. Use fixed-width forms
such as `aligned` for multiline equations. Full-width layouts and characters
with no bundled outline produce an error.

### Write an equation and derive the next step

```tsx
import { Scene, Tex, Write, TransformMatchingTex, timeline } from "plastic/motion";

export default function Graphic({ time, width, height }) {
  const caption = Tex(String.raw`\frac{1}{2} \cdot 2 = 1`, {
    x: width / 2, y: height / 3, size: 44, fill: "#78dce8",
  });
  const style = { x: width / 2, y: height * 0.7, size: 64, fill: "#ffe6b3" };
  const first = Tex("{{2x}} + {{3}} = {{11}}", style);
  const next = Tex("2x = 11 - 3", { ...style, isolate: ["2x", "11", "3"] });
  const last = Tex("{{2x}} = {{8}}", style);
  const scene = timeline(t => {
    t.add(caption);
    t.play(Write(first), 1.2);
    t.wait(0.3);
    t.play(TransformMatchingTex(first, next), 0.9, { ease: "inOutCubic" });
    t.play(TransformMatchingTex(first, last), 0.9);
  });
  return <Scene scene={scene} time={time} width={width} height={height} />;
}
```

`Write` draws each glyph outline before it fills it. The starts overlap.
Use `t.add` for static equations or `Write` for an entrance.

`TransformMatchingTex` moves matching parts and fades the rest. To keep an
expression together, mark it on both equations with `{{...}}` or with matching
TeX substrings in `isolate`. Double braces also work inside math arguments.
Braces inside literal `\text` and `\mbox` stay literal. Use complete expressions
so the TeX remains valid.
Unmarked glyphs match by outline. Repeated matches pair in order of appearance.
Use the original object for later cues. The next cue starts from the last destination.

## Shape morphs

Use `Morph(a, b)` with SVG path strings or with `Path`, `Circle`, `Dot`, `Rect`,
`Line`, and `Arrow` objects. Use shape objects to set position and paint. `Morph`
interpolates outlines even when both objects have the same kind. `Transform`
does this automatically when two geometric shapes have different kinds.

```tsx
import { Circle, Morph, Path, Rect, Scene, Transform, timeline } from "plastic/motion";

export default function Graphic({ time, width, height }) {
  const style = { x: width / 2, y: height / 2, fill: "#78dce8", stroke: "none" };
  const disk = Circle({ ...style, r: 64 });
  const square = Rect({ ...style, width: 128, height: 128, rx: 12 });
  const kite = Path({ ...style, d: "M0,-82 L65,0 0,82 -65,0 Z" });
  const scene = timeline(t => {
    t.play(Transform(disk, square), 1, { ease: "smooth" });
    t.play(Morph(disk, kite), 1, { ease: "smooth" });
  });
  return <Scene scene={scene} time={time} width={width} height={height} />;
}
```

The cue endpoints use the original geometry. Between them, the renderer
samples curves and interpolates the points. Open paths keep their endpoints in
order. Compound paths pair their contours in path order. Extra contours shrink
or grow from a point. For a hole, keep the inner contour wound opposite to the
outer contour in both paths. Reversing all contours together keeps the hole.

The renderer loads MathJax 3.2.2 (Apache-2.0) and flubber 0.4.2 (MIT) from
the local npm install. Keep the license files and copyright notices with
redistributed copies.

## Code blocks

`codeBlock(source, options)` makes a timeline target. Render it with
`<CodeBlock block={block} scene={scene} time={time} />` inside an SVG.
Without `scene`, the component draws the full source. Use an SVG group to
position several code layers together. `Scene` draws the geometric shapes
above. Keep those shapes on a separate timeline when you use both layers.

```tsx
import { CodeBlock, codeBlock, timeline, TypeOn, Focus, Callout, ScrollTo, Dim } from "plastic/motion";

export default function Graphic({ time, width, height }) {
  const code = codeBlock([
    "const entry = readLocalFile();",
    "const report = format(entry);",
    "save(report);",
    "// Done",
  ].join("\n"), {
    x: 40, y: 40, lang: "ts", fontSize: 28, lineNumbers: true, visibleLines: 3,
  });
  const scene = timeline(t => {
    t.play(TypeOn(code, { by: "line" }), 1.2);
    t.play(Focus(code, [2]), 0.3);
    t.play(Callout(code, 2, "Build the report"), 0.3);
    t.wait(0.6);
    t.play(Callout(code, 2, null), 0.2);
    t.play(Focus(code, []), 0.2);
    t.play(ScrollTo(code, 2), 0.5, { ease: "inOutCubic" });
    t.play(Dim(code, [2]), 0.25);
  });
  return <svg width={width} height={height}>
    <CodeBlock block={code} scene={scene} time={time} />
  </svg>;
}
```

The top-left corner is `x, y`. Set `fontSize` (default 24), `padding`
(20), `radius` (12), and `lineNumbers` (off). Long lines do not wrap.
The panel fits the longest line, and `width` sets a minimum.
`visibleLines` fixes the viewport height. Without it, all lines fit.
Tabs advance to the next four-column stop. ASCII uses bundled JetBrains
Mono. Other glyphs fit the same column grid.
Lines of 16,384 characters or more draw without syntax colors.

Shiki highlights source offline. Set `lang` to `ts` (the default), `tsx`,
`js`, `jsx`, `rust`, `python`, `go`, `swift`, `json`, `bash`, `css`,
`html`, `markdown`, `sql`, `yaml`, or `diff`. The themes are
`github-dark` (the default) and `github-light`.

| Action | Effect |
| --- | --- |
| `TypeOn(code, { by: "char" })` | Reveals one character at a time. Use `by: "line"` for whole lines. The cursor stays solid while typing. Set `cursor: false` to hide it. |
| `Focus(code, lines)` | Dims all lines except the selected lines. Pass `[]` to restore full opacity. |
| `Dim(code, lines)` | Dims only the selected lines. Omit `lines` to dim all lines. |
| `ScrollTo(code, line)` | Moves the line to the top of the viewport, or as close to the top as the remaining lines allow. |
| `Callout(code, line, text)` | Marks the line and fades in a short note. Pass `null` to dismiss the note. |
| `MorphCode(a, b)` | Slides matched syntax tokens into place and fades removals and additions. It keeps the identity and layout options of `a`. |

Line numbers start at 1. `Focus` and `Dim` accept one line or an array.
Pair long reveals with `ScrollTo` to bring the cursor into view. The
cursor and every action follow the timeline clock, including on seeks.

### Animate a code diff

Pass the destination source directly to `MorphCode` to use the original
language and theme. A second `codeBlock` can supply a different language
or theme. The next morph starts from the previous destination.

```tsx
import { CodeBlock, codeBlock, MorphCode, timeline } from "plastic/motion";

export default function Graphic({ time, width, height }) {
  const before = codeBlock("const total = x + x;\nlog(total);", {
    x: 40, y: 40, lineNumbers: true, width: 660, visibleLines: 4,
  });
  const after = "const x = 10;\nconst total = x * x;\nlog(total);";
  const scene = timeline(t => {
    t.add(before);
    t.wait(0.6);
    t.play(MorphCode(before, after), 1, { ease: "inOutCubic" });
    t.wait(0.6);
  });
  return <svg width={width} height={height}>
    <CodeBlock block={before} scene={scene} time={time} />
  </svg>;
}
```

## Render checks

Run `node --test` from `tools/code-render`. The golden hashes use the pinned
Playwright headless shell (revision 1255) on macOS arm64. If the shell is missing,
install it before testing with `node node_modules/playwright-core/cli.js install chromium-headless-shell`.

The 1080p60 tests each check 60 distinct PNG frames on a warm export renderer.
One runs the shape example, and one morphs a 30-line code block.
The equation derivation test reports timing without a limit:

```sh
node --test --test-concurrency=1 --test-name-pattern=1080p60 motion/tex/render.test.mjs
```

On an idle machine, run the timed checks on their own:

```sh
PLASTIC_CHECK_MOTION_BUDGET=1 node --test --test-concurrency=1 --test-name-pattern=1080p60 motion/{,code/}render.test.mjs
```

The timed check requires a mean of 125 ms/frame or less. That is 7.5 seconds
per second of footage. It includes Chromium's frame callbacks, PNG capture,
and file writes. It does not measure realtime preview.

## Graphs

Use `Scene.palette` and `Scene.type` for neutral surfaces and text. In `BarChart` and `BarRace`,
set `emphasis` to a zero-based index or exact category label. The selected bar uses `fill`
(the kit accent by default). The other bars use `mutedFill`. Without emphasis, the bars
share a neutral fill unless you supply one. `BarChart({ valueLabels: true })` draws values at
bar ends and suppresses that chart's grid, even when its axes have `grid: true`.

### Draw a function plot

`Axes` takes a rectangle in SVG coordinates and increasing `[min, max]` ranges
for `xRange` and `yRange`. `axes.c2p(x, y)` maps a data point to `[svgX, svgY]`.
The axes meet at zero, or at the nearest edge when zero is outside a range.
`xTicks` and `yTicks` each accept a tick count or a list of data coordinates.
Axes skip marks and numbers that are too close together. Axis titles take
priority over numbers. Set `tickLabels: false` to keep the marks without numbers.

```tsx
import { Axes, Create, Plot, Scene, timeline } from "plastic/motion";

export default function Graphic({ time, width, height }) {
	const axes = Axes({ x: 46, y: 32, width: width - 90, height: height - 66,
		xRange: [-3, 3], yRange: [-1.5, 1.5], xTicks: 7, xLabel: "x", yLabel: "sin(x)", grid: true });
	const plot = Plot(x => Math.sin(x), { axes, domain: [-3, 3], samples: 33, stroke: "#78dce8" });
	const scene = timeline(t => {
		t.play(Create(axes), 0.6);
		t.play(Create(plot), 1.4, { ease: "smooth" });
	});
	return <Scene scene={scene} time={time} width={width} height={height} />;
}
```

Use a pure function with `Plot`. The domain defaults to `axes.xRange`.
If you omit `axes`, the plot uses a 320 by 180 rectangle at the SVG origin.
Its x-range is `domain` or `[-1, 1]`, and its y-range is `[-1, 1]`.
`samples` sets the initial number of sample points, from 2 to 1025. The default
is 65. `Plot` adds points where the curve bends and clips it to the axes.
It leaves gaps at non-finite values and jumps that it cannot resolve. Increase
`samples` if rapid changes fall between the points that `Plot` checks. `Create(plot)`
draws the visible runs from left to right. `plot.at(x)` gives a point on the
function in SVG coordinates, or `null` outside the plotted range or at a
non-finite value.

### Animate chart values and rank

`LineChart`, `BarChart`, and `AreaChart` take `{ axes, values, labels }`.
`values` is an array of numbers inside `axes.yRange`. Optional `labels` stay
with the points or bars. The points and bars are evenly spaced on the x-axis.
If you use category labels under the chart, set `xTicks: 0` on the axes.
Bars and areas use zero as their baseline, or the nearest edge if zero is
outside the range. To animate growth, start with values on the baseline.
`ChartTo(chart, values)` requires the same number of values as the first dataset.
Pass `{ ease: "smooth" }` as the third argument to ease the transition.

`BarRace` takes `{ data, max, x, y, width, height }`. Each row in `data` has
a unique `label` and a `value` between zero and `max`. `ChartTo` matches rows
by label, keeps their colors, and moves them to their new ranks. The initial
label order breaks ties. Each dataset must contain the same labels.

```tsx
import { BarRace, ChartTo, Scene, timeline } from "plastic/motion";

export default function Graphic({ time, width, height }) {
	const race = BarRace({ x: 96, y: 25, width: width - 145, height: height - 50, max: 100,
		data: [{ label: "North", value: 65 }, { label: "South", value: 42 }, { label: "West", value: 30 }] });
	const scene = timeline(t => {
		t.add(...race.shapes);
		t.play(ChartTo(race, [{ label: "West", value: 90 }, { label: "North", value: 70 },
			{ label: "South", value: 54 }], { ease: "smooth" }), 2);
	});
	return <Scene scene={scene} time={time} width={width} height={height} />;
}
```

Use `t.add(...axes.shapes, ...chart.shapes)` to show axes and a chart at the
start. Use `t.play(Create(axes))` or `t.play(Create(chart))` to reveal them.
Both `Create` calls return a cue group.

### Follow a curve with a tangent

`CurveDot` and `TangentLine` take a plot and a starting data `x`. Use the same
`MoveAlongPath` cue endpoints and easing to keep the dot on the tangent.
`MoveAlongPath` travels at even steps in data x with linear easing. It also
accepts a plain `Dot` and explicit `{ from, to }` data coordinates.

```tsx
import { Axes, CountTo, Counter, CurveDot, MoveAlongPath, Plot, Scene, TangentLine,
	parallel, timeline } from "plastic/motion";

export default function Graphic({ time, width, height }) {
	const axes = Axes({ x: 43, y: 25, width: width - 80, height: height - 74,
		xRange: [-2, 2], yRange: [0, 5], grid: true });
	const plot = Plot(x => x * x, { axes, stroke: "#78dce8" });
	const dot = CurveDot(plot, { x: -1.5, r: 5, fill: "#a9dc76" });
	const tangent = TangentLine(plot, { x: -1.5, length: 70, stroke: "#a9dc76" });
	const count = Counter({ x: width / 2, y: height - 13, value: -1.5, decimals: 2, prefix: "x = " });
	const scene = timeline(t => {
		t.add(...axes.shapes, plot, tangent, dot, count);
		t.play(parallel(MoveAlongPath(dot, plot, { to: 1.5 }),
			MoveAlongPath(tangent, plot, { to: 1.5 }), CountTo(count, 1.5)), 2);
	});
	return <Scene scene={scene} time={time} width={width} height={height} />;
}
```

`SecantLine(plot, { x, dx, length })` draws a line through the points at `x`
and `x + dx`. `length` sets its minimum length in SVG units.
`SecantToTangent(secant)` brings the second point toward the first until the
line matches the tangent. You can move the result along the plot in a later
cue. A tangent uses samples on one side at the end of the domain. Dots and
lines are hidden when their required points leave the plot.
`Counter` accepts the same styling as `Text`, with `decimals`, `prefix`, and
`suffix` for formatting. `CountTo(counter, value)` animates the number.

### Run the graph checks

Run the graph golden PNG checks and the plot timing with
`node --test motion/graph/render.test.mjs`. The graph timing reports 60 captures
at 1080p and does not enforce a budget.

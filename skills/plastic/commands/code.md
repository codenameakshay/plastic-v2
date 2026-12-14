# Code graphics

A `<code>` item is a TSX program that returns the picture for one frame. Use it for titles, diagrams, and graphics that move with the timeline.

## Check and place a graphic

Save this example as `tag.tsx`. The title moves up 24 pixels and comes into view over the first half second.

```tsx tag.tsx
import { Fragment } from "react";

export default function Graphic({ time, width, height }) {
	const progress = Math.min(1, Math.max(0, time / 0.5));
	return (
		<Fragment>
			<div style={{ width, height, display: "grid", alignItems: "end", justifyItems: "start" }}>
				<span style={{
					margin: "0 7% 8%", color: "#f3f5ec", fontFamily: "Inter, sans-serif",
					fontSize: height * 0.065, fontWeight: 500, opacity: progress,
					transform: `translateY(${24 * (1 - progress)}px)`,
				}}>Field notes</span>
			</div>
		</Fragment>
	);
}
```

```sh
plastic code check tag.tsx --duration 2 --sheet tag.png
plastic graphic ./edit.plastic tag.tsx --at 0.5 --duration 2
plastic look ./edit.plastic --at 0.25,0.5,1.5 --out review
```

The sheet shows six evenly spaced frames. To see exact moments instead, pass `--at 4,7.1,8.1,12.8` (comma-separated seconds, each within `--duration`; it cannot be combined with `--frames`). Example: `plastic code check tag.tsx --width 1080 --height 1920 --duration 72.83 --at 4,7.1 --sheet s.png`. The first command fails if the source fails to draw or if it paints nothing at the sampled times. The second command places the graphic on the top Graphics track. The third command shows the footage before the graphic, at its start, and after it fades in.

## Frame inputs and output

Export one synchronous default function with exactly one input parameter. It can accept the input object by name or destructure it. Put helpers and values inside that function. At module scope, keep only the imports, types, and default export.

| Input | Meaning |
| --- | --- |
| `time` | Seconds in the graphic. An untrimmed item starts at zero. A trimmed item starts at its source `in` point. |
| `frame` | The integer frame in the graphic, `round(time * fps)`. Plastic computes it, so it carries no float error. |
| `fps` | The project's frame rate. `code check` takes it from `--fps` (default 30). |
| `width`, `height` | The composition dimensions, before Plastic fits it to the frame. |
| `assets` | Media bindings declared for the graphic. The default is an empty object. |

Plastic can request frames in any order. Use `frame` for exact beats, such as `frame >= 10` for "from frame 10", because `time >= 10 / 24` can miss by one frame. Derive opacity, positions, and transforms from `time` instead of a clock, a CSS animation, or a value left over from the previous frame. Return native JSX or SVG. Assign a stable `key` to each element in a list. Leave the root background transparent if footage belongs behind it. Plastic centers and fits the composition without stretching it.

The supported value imports are `Fragment` from `react`, `Canvas` from `@react-three/fiber`, `Lottie` from `@plastic/lottie`, `Sketch` from `@plastic/p5`, and deterministic APIs from `three`. React hooks, `drei`, Three.js loaders, network requests, and dynamic imports are unavailable. Use `Inter, sans-serif` for reproducible text. Other named families depend on the host. The lint rejects system font stacks and stacks that start with a generic family.

Mutate only fresh values created inside the function, such as a local `const style = {}`. Do not assign to properties of the input object, assets, or aliases of shared values. Build them fresh for every frame.

## Bind an image or video

Provide one `--asset` per name. With the `graphic` command, the target can also be the name or ID of existing project media. In a timeline, set `codeComposition.assets` to a map from names to media IDs. Write each one as a bare ID, or as an object when the asset is a video that starts later or loops:

```tsx
codeComposition={{source: "...", width: 1080, height: 1920,
  assets: {sky: "sky-photo", walker: {src: "walker-clip", in: 2.5, loop: true}}}}
```

Each entry has `url`, `width`, `height`, and `kind`. Video entries also have `duration`. For a video, pass `--asset footage=./footage.mp4,in=2,loop` and use the URL on an `img` element. Plastic supplies a still at graphic time plus the offset. Without `loop`, the last frame holds. Video assets are silent. Each image can use up to 8 MiB, with a total of 32 MiB per graphic.

To use only the person in an image or video, add `matte: true`, or `,matte` to `--asset`. The `url` then shows the person on a transparent background, so you do not need a separate matte or an SVG mask. Plastic makes the matte with Apple Vision. The first frame in each 10-second window of a video takes a few seconds.

```tsx
assets: {walker: {src: "walker-clip", in: 2.5, matte: true}}
```

Save this example as `badge.tsx`. It draws a project image in the upper-left corner without hiding the rest of the frame.

```jsx badge.tsx
export default function Graphic({ width, height, assets }) {
	return <img src={assets.badge.url} style={{
		position: "absolute", left: 0, top: 0, width: width / 4, height: height / 4,
	}} />;
}
```

```sh
plastic media add ./edit.plastic badge.png --id badge
plastic code check badge.tsx --asset badge=badge.png --duration 2
plastic graphic ./edit.plastic badge.tsx --at 0.5 --duration 2 --asset badge=badge
plastic look ./edit.plastic --at 1.5 --out badge-review
```

The standalone check reads the file. The timeline placement refers to the saved media ID.

## Start partway into a video binding

Save this example as `inset.tsx`. Use a two-second source named `detail.mp4`.

```jsx inset.tsx
export default function Graphic({ width, height, assets }) {
	return <img src={assets.detail.url} style={{
		position: "absolute", left: 0, top: 0, width: width / 4, height: height / 4,
	}} />;
}
```

```sh
plastic media add ./edit.plastic detail.mp4 --id detail
plastic code check inset.tsx --asset detail=detail.mp4,in=1.25,loop --duration 1.5 --width 160 --height 90 --out check-loop
plastic code check inset.tsx --asset detail=detail.mp4,in=1.25 --duration 1.5 --width 160 --height 90 --out check-hold
plastic graphic ./edit.plastic inset.tsx --at 0.5 --duration 1.5 --asset detail=detail,in=1.25,loop
plastic look ./edit.plastic --at 0.5,1.5 --width 160 --out inset-review
```

The first check wraps to the beginning when the sample passes the end of the source. The second check holds the last source frame. The placement uses the same loop as the first check.

## Make graphics from a data list

Save the graphic template as `cue.jsx`. The generator replaces `__COLOR__` with a color value before Plastic renders the graphic.

```jsx cue.jsx
export default function Graphic({ width, height }) {
	const color = __COLOR__;
	return <div style={{ width, height, background: color }} />;
}
```

Save the data as `cues.json` in the same directory. Give each row a stable item ID and an explicit timeline range.

```json cues.json
[
	{ "id": "warm", "start": 0, "end": 1, "color": "#ff2000" },
	{ "id": "cool", "start": 1, "end": 2, "color": "#00c8ff" }
]
```

Save the generator as `cues.tsx` next to both files.

```jsx cues.tsx
import { readFileSync } from "node:fs";

const template = readFileSync("cue.jsx", "utf8");
const rows = JSON.parse(readFileSync("cues.json", "utf8"));

export default (
	<timeline aspect="16:9">
		<track id="cues" kind="video">
			{rows.map(({ id, start, end, color }) => (
				<code key={id} id={id} start={start} end={end} codeComposition={{
					width: 160, height: 90,
					source: template.replace("__COLOR__", JSON.stringify(color)),
				}} />
			))}
		</track>
	</timeline>
);
```

Create an empty project for this example because the generator supplies a complete timeline. Use `--eval` only with scripts you trust.

```sh
plastic project create "Color cues" --out ./cues.plastic
plastic source check ./cues.plastic cues.tsx --eval
plastic source apply ./cues.plastic cues.tsx --eval
plastic look ./cues.plastic --at 0.5,1.5 --width 160 --out cue-frames
```

At 0.5 seconds the frame is red-orange. At 1.5 seconds it is blue.

## Check that a graphic uses only frame inputs

Save this example as `clock.tsx`.

```jsx clock.tsx
export default function Graphic() {
	return <div>{Date.now()}</div>;
}
```

```sh
plastic code check clock.tsx --no-render
```

This check fails because a wall clock makes the same frame change between renders. Use `time` for animation.

## Read lint findings

Use the rule code and line and column in each finding. For example, `blocked-global` means that the graphic reads something outside its frame inputs. In a timeline, a code lint error stops the apply and leaves the saved edit unchanged.

For a standalone check, save one row's program as `rejected.tsx`. Do not include the rule column. To check the timeline path, put the same program in the `codeComposition.source` string of a `<code>` item in `rejected-edit.tsx`. All three commands must reject it.

| Rule | Program |
| --- | --- |
| syntax-error | `export default function Graphic({time}) { return <div>; }` |
| composition-contract | `export default function Graphic({time}, extra) { return <div>{time}</div>; }` |
| async-code | `export default async function Graphic({time}) { return <div>{time}</div>; }` |
| nondeterministic-font | `export default function Graphic({time}) { return <div style={{fontFamily:"system-ui"}}>{time}</div>; }` |
| blocked-global | `export default function Graphic({time}) { return <div>{Date.now()}</div>; }` |
| blocked-constructor | `export default function Graphic({time}) { return <div>{String(new Date())}</div>; }` |
| unsupported-global | `export default function Graphic({time}) { return <div>{String(Intl)}</div>; }` |
| nondeterministic-random | `export default function Graphic({time}) { return <div>{Math.random()}</div>; }` |
| nondeterministic-three-api | `import * as THREE from "three"; export default function Graphic({time}) { return <div>{THREE.MathUtils.generateUUID()}</div>; }` |
| persistent-state | `const label = "Count"; export default function Graphic({time}) { return <div>{label}</div>; }` |
| unsupported-react-api | `import { useState } from "react"; export default function Graphic({time}) { return <div />; }` |
| unsupported-r3f-api | `import { useFrame } from "@react-three/fiber"; export default function Graphic({time}) { return <div />; }` |
| unsupported-lottie-api | `import { Player } from "@plastic/lottie"; export default function Graphic({time}) { return <div />; }` |
| unsupported-p5-api | `import { Player } from "@plastic/p5"; export default function Graphic({time}) { return <div />; }` |
| self-timed-animation | `export default function Graphic({time}) { return <div style={{transition:"opacity 1s"}} />; }` |
| external-asset | `export default function Graphic({time}) { return <img src="https://example.invalid/image.png" />; }` |
| unstable-object-identity | `export default function Graphic({time}) { return [<div>{time}</div>]; }` |
| unsupported-import | `import { helper } from "./helper"; export default function Graphic({time}) { return <div />; }` |
| runtime-owned-prop | `import { Canvas } from "@react-three/fiber"; export default function Graphic({time}) { return <Canvas dpr={1} />; }` |
| runtime-owned-name | `export default function Graphic({time}) { const __plasticLabel = "Count"; return <div>{__plasticLabel}</div>; }` |
| escape-hatch | `export default function Graphic({time}) { return <div>{String(Array.prototype)}</div>; }` |

```sh
plastic code check rejected.tsx --no-render
plastic source check ./demo.plastic rejected-edit.tsx
plastic source apply ./demo.plastic rejected-edit.tsx
```

Fix the source before you retry. Use a static import from the supported list, derive motion from `time`, and bind files through `assets`.

## Put a graphic behind a person

Set `captionComposition` on the code item. Use `fallback:"front"` to keep the graphic visible while the matte is missing. A matte marks the person so Plastic can draw them in front of the graphic. In this CLI workflow, run `plastic mattes ./demo.plastic` to prepare it.

Provide a short video of a person in the center named `interview.mp4`. Save this edit as `behind.tsx`. The green band leaves the areas above and below it transparent.

```jsx behind.tsx
<timeline aspect="16:9">
  <track id="graphics">
    <code id="band" start={0} end={1} captionComposition={{mode:"behind-subject",fallback:"front"}}
      codeComposition={{width:320,height:180,source:"export default function Graphic({width,height}) { return <div style={{position:'absolute',top:height*0.4,width,height:height*0.25,background:'#00ff00'}} />; }"}} />
  </track>
  <track id="video"><clip id="speaker" src="./interview.mp4" start={0} end={1} muted /></track>
</timeline>
```

```sh
plastic source apply ./demo.plastic behind.tsx
plastic look ./demo.plastic --at 0.5 --width 320 --out band-before
plastic mattes ./demo.plastic
plastic look ./demo.plastic --at 0.5 --width 320 --out band-behind
```

Compare the same frame before and after preparing mattes. The band stays visible at the sides. The person covers the part that crosses them.

# Timeline shaders

A `<shader>` replaces the composite below it on every frame within its placement. Put the shader on a video track above the footage it affects. Tracks above the shader draw over the result.

## Solid colour card

A shader that never reads `u_input` generates the whole frame, so it works as a full-frame colour card (for example a yellow card behind big words). `verify` counts such a card as covering the frame, at full amount with region `all`.

```tsx
<shader name="Yellow card" start={2} end={3} shaderComposition={{ source: 'void main() { fragColor = vec4(0.98, 0.99, 0.56, 1.0); }', amount: 1, region: "all" }} />
```

## Shader composition

This shader shifts the red and blue samples by a fraction of the frame width. Add it to a video track in the timeline TSX.

```tsx
<shader name="Split colors" start={2} end={6}
	shaderComposition={{
		source: 'void main() { vec2 d = vec2(distanceX, 0.0); vec4 center = texture(u_input, v_uv); fragColor = vec4(texture(u_input, v_uv + d).r, center.g, texture(u_input, v_uv - d).b, center.a); }',
		params: { distanceX: 0.012 },
		controls: { distanceX: { label: "Channel distance", min: 0, max: 0.05, step: 0.001, format: "percent" } },
		amount: 0.6,
		fadeIn: 0.25,
		fadeOut: 0.5,
		region: "all",
	}}
/>
```

Write GLSL ES 3.00 with `void main()` and assign `fragColor`. Omit the version, precision, and uniform declarations. Plastic provides the following values.

| Name | Type | Meaning |
| --- | --- | --- |
| `u_input` | `sampler2D` | Premultiplied RGBA of the layers below. A pixel with no content is transparent black. |
| `u_layer` | `sampler2D` | Premultiplied RGBA of the item named in `layer`. Transparent when it is not on screen. |
| `u_matte` | `sampler2D` | Frame-space grayscale matte of prepared subject cutouts below the shader. |
| `u_hasMatte` | `float` | One when a matte is available, zero otherwise. |
| `u_time`, `u_duration` | `float` | Time since the item started, and item length, in seconds. |
| `u_progress` | `float` | Fraction of the item that has played, from zero to one. |
| `u_resolution` | `vec2` | Width and height in output pixels. |
| `v_uv` | `vec2` | Normalized position, with the origin at the bottom left. |
| `fragColor` | `vec4` | The replacement pixel. Return premultiplied RGBA if alpha is below one. |

A number in `params` becomes a `float`. An array of two, three, or four numbers becomes a vector. Start the identifier with a letter or underscore. Plastic reserves its own names and names that start with `gl_`.

`controls` describes the editor control for each parameter. Plastic saves the labels, ranges, and formats. The fields are `label`, `min`, `max`, `step`, `format`, and `toggle`. Formats are `number`, `percent`, `seconds`, `color`, and `point`.

`defaults` records the values that Reset restores. Give each default the same name and shape as its entry in `params`. A default does not change the current value. Imported shaders keep valid authored defaults.

`amount` mixes the replacement with the input. Its default is one. `fadeIn` and `fadeOut` are ramp lengths in seconds. `region` is `all`, `subject`, or `background`. With no matte, `subject` leaves the input unchanged and `background` affects the whole image. Use `plastic cutout ./edit.plastic camera-item` to prepare a subject cutout, then place the shader above the cutout.

## Animate a param

`paramKeyframes` moves a param that is one number. Keys use item seconds and take the easing names in [keyframes](keyframes.md). The value in `params` still sets the type.

```tsx
<shader start={0} end={2} shaderComposition={{ template: "preset:pixelate", paramKeyframes: { cells: [{ time: 0, value: 6, easing: "expo-in" }, { time: 0.6, value: 240 }] } }} />
```

## Read a second picture

`layer` names a video, image, text or code item, and the program reads it as `u_layer`. That item is not drawn itself. Its transparent areas have alpha 0. Use it for displacement, or for a transition that mixes two shots. This one uncovers the clip `next` through the bright parts of the picture first:

```tsx
<timeline aspect="16:9">
	<track id="mix" kind="video"><shader start={1} end={2} shaderComposition={{ layer: "next",
		source: 'void main() { vec4 a = texture(u_input, v_uv); vec4 b = texture(u_layer, v_uv); float l = dot(a.rgb, vec3(0.299, 0.587, 0.114)); fragColor = mix(a, b, smoothstep(l - 0.1, l + 0.1, u_progress * 1.2 - 0.1)); }' }} /></track>
	<track id="under" kind="video"><clip id="next" src="./b.mp4" start={1} end={2} in={0} out={1} muted /></track>
	<track id="picture" kind="video"><clip src="./a.mp4" start={0} end={2} in={0} out={2} muted /></track>
</timeline>
```

## File-backed shaders and presets

`template` replaces inline `source` with a GLSL path relative to the timeline TSX file. If you pass the timeline on stdin, the path is relative to the project directory. If a `shaders.json` beside the GLSL file lists that file, its `params` supply defaults. The placement values take precedence. The manifest also supplies the editor controls for a file-backed shader.

Use `template: "preset:duotone"` to start with a [bundled preset](../techniques/shaders-presets.md). The preset supplies its program, controls, and reset values. Use `params` to override the initial values. This syntax does not need the reference editor or a project file with the GLSL.

Imported reference editor presets are shader programs, not a separate item type. Use the program and its parameter values in `shaderComposition`.

## Check and render a file-backed shader

Save this program as `shaders/review.glsl` alongside your authoring files.

```text review.glsl
void main() {
    vec4 below = texture(u_input, v_uv);
    fragColor = vec4(tint * u_progress * below.a, below.a);
}
```

Add this track above the footage and below any overlays in `timeline.tsx`.

```jsx timeline.tsx
<track id="shaders" name="Shaders" kind="video">
    <shader id="review-tint" name="Review tint" start={1} end={2}
        shaderComposition={{ template: "shaders/review.glsl", params: { tint: [0, 1, 0] } }}
    />
</track>
```

```sh
plastic source check ./edit.plastic timeline.tsx
plastic source apply ./edit.plastic timeline.tsx
plastic look ./edit.plastic --at 0.5,1.5,2.5 --out shader-review
```

The first command runs GLSL preflight for new or changed shaders. It does not save the edit. If it reports a shader error, correct the source before you apply it.

At 1.5 seconds, the shader replaces the picture beneath it with half-intensity green. The frames at 0.5 and 2.5 seconds show the unmodified footage.

## Where shaders render

Review frames, the editor, and local export use the same shader pass. Each frame uses only the inputs listed above. No state carries from the previous frame. Export refuses a shader that fails validation within the requested range.

## Share defaults in a shader manifest

Keep the same timeline edit. Replace `shaders/review.glsl` with this version. It multiplies the tint by `strength`.

```text review-with-default.glsl
void main() {
    vec4 below = texture(u_input, v_uv);
    fragColor = vec4(tint * strength * u_progress * below.a, below.a);
}
```

Save this manifest in `shaders/shaders.json`. The placement still sets `tint` to green, so it overrides the red default. The placement omits `strength`, so the manifest supplies `0.5`.

```json shaders.json
{
    "review-tint": {
        "file": "review.glsl",
        "params": { "tint": [1, 0, 0], "strength": 0.5 },
        "controls": {
            "tint": { "label": "Tint", "format": "color" },
            "strength": { "label": "Strength", "min": 0, "max": 1, "step": 0.05 }
        }
    }
}
```

```sh
plastic source check ./edit.plastic timeline.tsx
plastic source apply ./edit.plastic timeline.tsx
plastic look ./edit.plastic --at 1.5 --out shader-default
plastic source print ./edit.plastic --tsx > timeline.tsx
plastic source check ./edit.plastic timeline.tsx
```

The frame shows quarter-intensity green. The printed item keeps the relative `template` path rather than expanding the GLSL inline. Keep `timeline.tsx` next to the `shaders` directory when you check it again.

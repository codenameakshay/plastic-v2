# Bundled shader presets

Plastic can resolve `preset:<id>` without the reference editor. Use a preset on any video track. Put an effect above the footage it reads. Put a background below the items it must not cover.

```tsx
<shader name="Two-color print" start={2} end={6}
    shaderComposition={{ template: "preset:duotone", params: { balance: 0.65 } }}
/>
```

The placement sets `balance` to `0.65`. Reset restores the bundled default. To make a custom version, use inline GLSL or a file-backed template. See [shader](../commands/shader.md) for the contract.

- Stylize: `duotone`, `tritone`, `gradient-map`, `posterize`, `solarize`, `halftone`, `dither`, `engraving`, `watercolor`, `pixelate`, `chromatic-aberration`, `glitch`, `vhs`, `crt-screen`, `light-leak`, `lens-flare`, `zoom-blur`, `tilt-shift`, `pencil-sketch`, `slice-glitch`, `spin-blur`.
- Overlays: `sparkles`, `dust`, `light-sweep`, `light-streaks`, `confetti`, `speed-lines`. They draw over the footage below and leave it otherwise unchanged.
- Distort: `bulge`, `spherize`, `lens-distortion`, `twirl`, `wave-distortion`, `kaleidoscope`, `mirror`, `polar-coordinates`, `fluted-glass`, `glass-tiles`.
- Backgrounds: `aurora`, `mesh-gradient`, `flowing-gradient`, `plasma`, `swirl`, `marble`, `godrays`, `sunburst`, `spiral`, `conic-gradient`, `voronoi`, `stripes`, `studio-background`.

The bundled presets are Plastic implementations of these effects. They are not exact copies of the reference editor's pixels or parameter ranges.

## Overlays that reels use

`light-sweep` crosses the frame once over the length of the item, so the item's length sets its speed. It is brightest on bright parts, which suits logos, titles and products. The others run for as long as the item lasts. Put the shader above the clip, and give it half a second to two seconds on a hit.

```tsx
<timeline aspect="16:9">
	<track id="fx" kind="video">
		<shader start={0} end={0.8} shaderComposition={{template:"preset:light-sweep",params:{angle:25,width:0.2}}} />
		<shader start={1} end={2} shaderComposition={{template:"preset:sparkles",params:{density:0.6,color:[1,0.85,0.5]}}} />
	</track>
	<track id="v" kind="video"><clip src="./a.mp4" start={0} end={2} in={0} out={2} muted /></track>
</timeline>
```

`spin-blur` turns the picture into a wheel. For a spin cut, give it 0.15 s on each side of the cut and raise `amount` toward the cut with `paramKeyframes`.

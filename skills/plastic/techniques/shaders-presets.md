# Bundled shader presets

Plastic can resolve `preset:<id>` without the reference editor. Use a preset on any video track. Put an effect above the footage it reads. Put a background below the items it must not cover.

```tsx
<shader name="Two-color print" start={2} end={6}
    shaderComposition={{ template: "preset:duotone", params: { balance: 0.65 } }}
/>
```

The placement sets `balance` to `0.65`. Reset restores the bundled default. To make a custom version, use inline GLSL or a file-backed template. See [shader](../commands/shader.md) for the contract.

- Stylize: `duotone`, `tritone`, `gradient-map`, `posterize`, `solarize`, `halftone`, `dither`, `engraving`, `watercolor`, `pixelate`, `chromatic-aberration`, `glitch`, `vhs`, `crt-screen`, `light-leak`, `lens-flare`, `zoom-blur`, `tilt-shift`.
- Distort: `bulge`, `spherize`, `lens-distortion`, `twirl`, `wave-distortion`, `kaleidoscope`, `mirror`, `polar-coordinates`, `fluted-glass`, `glass-tiles`.
- Backgrounds: `aurora`, `mesh-gradient`, `flowing-gradient`, `plasma`, `swirl`, `marble`, `godrays`, `sunburst`, `spiral`, `conic-gradient`, `voronoi`, `stripes`, `studio-background`.

The bundled presets are Plastic implementations of these effects. They are not exact copies of the reference editor's pixels or parameter ranges.

# Transitions

`transitionIn` plays at the start of a clip, image, text or code item, and `transitionOut` at its end.

```tsx cross-dissolve.tsx
<timeline aspect="16:9">
	<track id="picture" kind="video">
		<clip id="one" src="./a.mp4" start={0} end={2} in={0} out={2} muted transitionOut={{presetId:"dissolve",duration:0.5}} />
		<clip id="two" src="./b.mp4" start={2} end={4} in={1} out={3} muted transitionIn={{presetId:"dissolve",duration:0.5}} />
	</track>
</timeline>
```

**To blend two shots, put the same transition on both sides of the cut.** The second clip then starts early and overlaps the first, using the half second of its source before `in`. With `transitionIn` alone, the second clip appears out of black, because the first one is already gone. Check, apply and verify warn about this.

| Preset | What it does |
| --- | --- |
| `dissolve` | Blends one shot into the next |
| `fade` | Fades through black |
| `push`, `wipe`, `fly` | Slides, uncovers or drifts in. Add `-left`, `-right`, `-up` or `-down` to `push` and `wipe`, or set `direction` |
| `iris`, `clock-wipe`, `blinds`, `radial-wipe` | Uncovers the next shot from a circle, a sweeping hand, slats or a soft circle |
| `zoom`, `cross-zoom` | Settles from a larger size, or zooms through |
| `luma-wipe` | The next shot arrives in its bright parts first |
| `page-curl` | The shot peels away like a page and uncovers the next one |
| `ripple` | Rings spread from the centre while the shots blend |
| `mask-glitch` | Blocks and strips of the next shot flicker in |
| `light-leak`, `film-burn`, `ink-bleed`, `chromatic-aberration` | Film and print looks |
| `morph-cut` | Hides a jump cut within one source. See [retime](retime.md) |
| `whip-pan` | Streaks out and in. Add `-left`, `-right`, `-up` or `-down` |
| `spin`, `flash`, `pixelate`, `glitch` | Hides the cut in a turn, a white hit, big pixels or a digital break |

The presets in the last two rows hide the cut inside each clip, so one side alone also works, except `glitch`. Keep them short: 0.15 to 0.3 s each side.

`duration` is in seconds, 0.5 if you leave it out. A cross-blend needs a written `duration`. `easing` takes the names in [keyframes](keyframes.md). An unknown preset draws a hard cut and gives a warning with the list of names.

# Keyframes and easing

`keyframeTracks` moves a clip, image, text or code item over time. Each track names one property and lists keys. Key times are seconds from the item start. The value holds before the first key and after the last.

```tsx
<clip id="shot" src="./a.mp4" start={0} end={2} in={0} out={2} muted
	keyframeTracks={[
		{property:"scale",easing:"back-out",keyframes:[{time:0,value:1.6},{time:0.4,value:1}]},
		{property:"x",keyframes:[{time:0,value:-300,easing:"expo-out"},{time:0.5,value:0,easing:"hold"},{time:1.2,value:80}]}
	]} />
```

`easing` on a track shapes every segment. `easing` on a key shapes the segment that starts there and wins over the track.

| Easing | Feels like |
| --- | --- |
| `linear` | Steady. The default. |
| `ease-in`, `ease-out`, `ease-in-out` | Gentle start, gentle stop, or both. |
| `expo-in`, `expo-out`, `expo-in-out` | A hard snap. `expo-out` lands punch-ins and slides. |
| `back-in`, `back-out` | Pulls back first, or passes the target and settles. |
| `elastic-out`, `bounce-out` | Rings like a spring, or drops and bounces. |
| `hold` | Stays on the value, then jumps to the next key. |
| `cubic-bezier(x1,y1,x2,y2)` | Any CSS curve. |

An unknown name is an error that lists these. Transitions take the same names in their `easing`. Speed ramps and `volumeKeyframes` are always linear between keys.

Add `loop:"repeat"` to a track to play its keys again until the item ends, or `loop:"ping-pong"` to play them back and forth.

## Properties

| Property | Unit |
| --- | --- |
| `x`, `y` | Design pixels from the frame centre |
| `scale`, `scaleX`, `scaleY` | Factors. `scaleX` and `scaleY` multiply `scale` for squash and stretch; a value that passes through 0 to -1 flips the layer like a card |
| `rotation`, `tiltX`, `tiltY` | Degrees. A tilt also needs `tilt` on the item |
| `opacity`, `shadowOpacity`, `sharpen` | 0 to 1 |
| `gaussianBlur`, `directionalBlur`, `borderRadius`, `maskFeather`, `maskExpand` | Design pixels. Blur and radius draw on video and images only |
| `cropLeft`, `cropTop`, `cropRight`, `cropBottom` | Percent cut from each edge |
| `maskX`, `maskY` | How far the mask moves, as a fraction of the picture |
| `maskW`, `maskH` | Size of a rect or ellipse mask, as a fraction of the picture |
| `glowIntensity`, `cornerTlX` to `cornerBlY` | See [effects](effects.md) |

Scale, rotation and stretch turn around the item's centre. `transform={{anchor:{x:-0.5,y:0.5}}}` moves that point: fractions of the uncropped picture from its centre, so this one is the bottom left corner. The anchor stays where it is on screen while the rest moves.

A property of an effect needs that effect on the item. Keys for `maskW` do nothing without a `mask`.

Splitting or cutting an item keeps its motion: the second piece continues where the first one stops. A curve cut in the middle can leave a key before 0 or after the end. Keep it, because it holds the shape of the curve.

## Animate a title

`textAnimation` brings a text item in, and `textAnimationOut` takes it out with the same presets. Both take `preset`, `duration` in seconds (0.6 if you leave it out), `delay` and `easing`.

```tsx title-in-out.tsx
<timeline aspect="16:9"><track id="t" kind="video">
	<text start={0} end={2} textContent="NEVER STOP" fontSize={190} fontWeight={900} textAnimation={{preset:"per-letter",duration:0.8}} textAnimationOut={{preset:"fade",duration:0.3}} />
</track></timeline>
```

| Preset | What the title does |
| --- | --- |
| `typewriter`, `per-word`, `per-letter` | Appears character by character, in whole words, or as letters that rise into place one after another |
| `wave` | Letters swing up and down along the line, then settle |
| `scramble`, `glitch` | Random characters turn into the text; `glitch` also shakes |
| `fade`, `blur`, `tracking-in` | Fades in, sharpens, or closes up its letter spacing |
| `rise`, `drop`, `slide-left`, `slide-right`, `settle-up`, `settle-down`, `bounce` | Moves into place |
| `zoom-in`, `zoom-out`, `pop`, `focus-pop`, `rotate-in` | Scales or turns into place |

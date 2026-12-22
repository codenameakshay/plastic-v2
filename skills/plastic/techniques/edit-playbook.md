# Edit playbook

Ways to cut a reel, a montage, an essay or an ad, and how to build each one in Plastic. Pick two or three that serve the idea. An edit that uses ten of them looks like a demo. Read [editing principles](editing-principles.md) first: they decide where to cut and what holds the edit together.

## Plan the edit first

1. **Find the spine.** For a reel or montage it is the music: run `plastic audio beats ./demo.plastic music --markers` and cut on those times. For an essay it is the narration: transcribe it and cut on sentence and idea changes.
2. **Open on the best second.** Show the peak shot or the strongest line first, then go back and earn it.
3. **Change pace on purpose.** Hold a calm shot before a burst of cuts, and drop the sound just before the hit. A constant rhythm stops being felt.
4. **Give one idea per moment.** One word, one move or one effect at a time.
5. **Look at it.** Render sheets around every cut with [look](../commands/look.md), then a [preview](../commands/preview.md). A frame that is mid-transition should still be a picture you like.

## Cuts and rhythm

**Punch in on the beat.** The shot lands a little large and settles. Vary the amount; repeat it only on strong beats.

```tsx punch-in.tsx
<timeline aspect="9:16"><track id="v" kind="video">
	<clip src="./a.mp4" start={0} end={0.5} in={0} out={0.5} muted keyframeTracks={[{property:"scale",easing:"expo-out",keyframes:[{time:0,value:3.7},{time:0.3,value:3.2}]}]} />
	<clip src="./b.mp4" start={0.5} end={1} in={1} out={1.5} muted keyframeTracks={[{property:"scale",easing:"expo-out",keyframes:[{time:0,value:3.7},{time:0.3,value:3.2}]}]} />
</track></timeline>
```

**Velocity edit.** Rush in, brake into slow motion on the beat, rush out. Use one to three in a video. Footage shot at 60 fps or more stays smooth; for less, add `speedInterpolation="flow"`.

```tsx velocity.tsx
<timeline aspect="16:9"><track id="v" kind="video">
	<clip src="./a.mp4" start={0} end={2} in={0} muted speedRamp={[{time:0,value:2.5},{time:0.5,value:2.5},{time:0.7,value:0.3},{time:1.5,value:0.3},{time:1.7,value:2}]} />
</track></timeline>
```

**Impact.** A white hit, a shake that dies away and a short glow, all on the same frame as the sound.

```tsx impact.tsx
<timeline aspect="16:9"><track id="v" kind="video">
	<clip src="./a.mp4" start={0} end={1} in={0} out={1} muted />
	<clip src="./b.mp4" start={1} end={2.5} in={0} out={1.5} muted transform={{scale:1.12}} transitionIn={{presetId:"flash",duration:0.25}} shake={{amount:45,frequency:14,rotation:1.5,decay:0.5}} />
</track></timeline>
```

**Whip into the next place.** End one shot on a pan and start the next with the same direction. Put a whoosh on the cut.

```tsx whip.tsx
<timeline aspect="16:9"><track id="v" kind="video">
	<clip src="./a.mp4" start={0} end={1} in={0} out={1} muted transitionOut={{presetId:"whip-pan-left",duration:0.2,easing:"ease-in"}} />
	<clip src="./b.mp4" start={1} end={2} in={0} out={1} muted transitionIn={{presetId:"whip-pan-left",duration:0.25,easing:"expo-out"}} />
</track></timeline>
```

**Record scratch and rewind.** Freeze, then play the last seconds backwards at three times the speed under a tape shader.

```tsx rewind.tsx
<timeline aspect="16:9">
	<track id="fx" kind="video"><shader start={1} end={2} shaderComposition={{template:"preset:vhs"}} /></track>
	<track id="v" kind="video">
		<clip src="./a.mp4" start={0} end={1} in={0} out={1} muted />
		<clip src="./a.mp4" start={1} end={2} in={0} out={3} playbackSpeed={3} playbackDirection="reverse" muted />
	</track>
</timeline>
```

**Hidden cut.** Match shape, position and movement on both sides, then cut hard. Read [the match cut recipe](../commands/recipes.md). Over one source, use `morph-cut`.

## Layers and illusions

**Video inside a word.** Let the word grow until one letter fills the frame, and the clip inside becomes the next shot. Put the anchor on a solid stroke, such as the I in WIN, so that the word grows out of it.

```tsx word-window.tsx
<timeline aspect="16:9">
	<track id="fill" kind="video"><clip src="./b.mp4" start={0} end={2} in={0} out={2} muted trackMatte={{item:"word"}} /></track>
	<track id="shape" kind="video"><text id="word" start={0} end={2} textContent="WIN" fontSize={400} fontWeight={900} transform={{anchor:{x:0.06,y:0}}} keyframeTracks={[{property:"scale",easing:"expo-in",keyframes:[{time:0.6,value:1},{time:1.8,value:30}]}]} /></track>
	<track id="back" kind="video"><clip src="./a.mp4" start={0} end={2} in={0} out={2} muted /></track>
</timeline>
```

**Clone or ghost trail.** For any picture use `echo` as it is. For trails behind a person, cut them out first with `plastic cutout ./demo.plastic clip` and put `mode:"behind"` on the cutout.

```tsx ghosts.tsx
<timeline aspect="16:9"><track id="v" kind="video">
	<clip src="./a.mp4" start={0} end={2} in={0} out={2} muted echo={{count:4,delay:0.1,decay:0.55}} />
</track></timeline>
```

**Light trails.** Night traffic, sparks and torches: `echo={{count:8,delay:0.07,decay:0.92,mode:"lighten"}}`.

**Text behind a person.** See [behind-subject compositing](behind-subject-compositing.md).

**Object sticker.** Cut out a product, car or pet with `plastic cutout ./demo.plastic clip --subject object`, then give it a white `stroke` and a hard `dropShadow`. See [behind-subject compositing](behind-subject-compositing.md).

**Four at once.** The `grid-2x2` layout shows four tracks in a grid. Start with one shot full frame, then switch to the grid on the drop. See layouts in [source](../commands/source.md).

**Double exposure.** A silhouette shot below, a texture or skyline above it with `blendMode:"screen"` for a dark silhouette or `"lighten"`. Remove colour from one of the two.

**Object wipe.** Draw a mask along the edge of something that crosses the frame, and show the next shot behind it. See the mask path in [effects](../commands/effects.md).

**Living collage.** Cut-outs with a white `stroke` and a hard `dropShadow`, each dropped in on a beat with `back-out`, over paper. `posterizeTime={{fps:8}}` makes them feel hand-placed.

```tsx collage.tsx
<timeline aspect="9:16">
	<track id="two" kind="video"><image src="./still.png" start={0.4} end={2} transform={{x:160,y:240,scale:0.6,rotation:7}} stroke={{color:"#ffffff",width:12}} dropShadow={{color:"#000000",opacity:0.5,distance:14,angle:120,blur:4}} posterizeTime={{fps:8}}
		keyframeTracks={[{property:"scale",easing:"back-out",keyframes:[{time:0,value:0},{time:0.35,value:0.6}]},{property:"rotation",loop:"ping-pong",easing:"ease-in-out",keyframes:[{time:0,value:5},{time:0.8,value:9}]}]} /></track>
	<track id="one" kind="video"><image src="./still.png" start={0} end={2} transform={{x:-140,y:-220,scale:0.6,rotation:-6}} stroke={{color:"#ffffff",width:12}} dropShadow={{color:"#000000",opacity:0.5,distance:14,angle:120,blur:4}} posterizeTime={{fps:8}}
		keyframeTracks={[{property:"scale",easing:"back-out",keyframes:[{time:0,value:0},{time:0.35,value:0.6}]}]} /></track>
	<track id="paper" kind="video"><shader start={0} end={2} shaderComposition={{source:"void main() { fragColor = vec4(0.94, 0.91, 0.84, 1.0); }"}} /></track>
</timeline>
```

**Floating card.** A screen recording or shot turned in space with soft corners and a shadow. Move the tilt slowly, a few degrees over the whole shot.

```tsx card.tsx
<timeline aspect="16:9">
	<track id="card" kind="video"><clip src="./a.mp4" start={0} end={2} in={0} out={2} muted transform={{scale:0.72}} borderRadius={28} dropShadow={{color:"#000000",opacity:0.6,distance:26,angle:120,blur:50}} tilt={{x:8,y:-22}}
		keyframeTracks={[{property:"tiltY",easing:"ease-in-out",keyframes:[{time:0,value:-22},{time:2,value:-10}]}]} /></track>
	<track id="back" kind="video"><shader start={0} end={2} shaderComposition={{template:"preset:mesh-gradient"}} /></track>
</timeline>
```

**Three panels.** Crop each shot to a third and bring the panels in one beat apart.

```tsx panels.tsx
<timeline aspect="16:9">
	<track id="p1" kind="video"><clip src="./a.mp4" start={0} end={2} in={0} out={2} muted crop={{left:34,right:34,top:0,bottom:0}} transform={{x:-625}} /></track>
	<track id="p2" kind="video"><clip src="./b.mp4" start={0.3} end={2} in={0} out={1.7} muted crop={{left:34,right:34,top:0,bottom:0}} keyframeTracks={[{property:"y",easing:"expo-out",keyframes:[{time:0,value:1080},{time:0.4,value:0}]}]} /></track>
	<track id="p3" kind="video"><clip src="./a.mp4" start={0.6} end={2} in={2} out={3.4} muted crop={{left:34,right:34,top:0,bottom:0}} transform={{x:625}} keyframeTracks={[{property:"y",easing:"expo-out",keyframes:[{time:0,value:-1080},{time:0.4,value:0}]}]} /></track>
</timeline>
```

## Type

**Word slam.** One word per beat, very large, settling fast. `difference` keeps white type readable over any picture.

```tsx slam.tsx
<timeline aspect="9:16">
	<track id="type" kind="video">
		<text start={0} end={0.5} textContent="NO" fontSize={300} fontWeight={900} blendMode="difference" keyframeTracks={[{property:"scale",easing:"expo-out",keyframes:[{time:0,value:4},{time:0.2,value:1.1}]}]} />
		<text start={0.5} end={1} textContent="SLEEP" fontSize={300} fontWeight={900} blendMode="difference" keyframeTracks={[{property:"scale",easing:"expo-out",keyframes:[{time:0,value:4},{time:0.2,value:1.1}]}]} />
	</track>
	<track id="v" kind="video"><clip src="./a.mp4" start={0} end={1} in={0} out={1} muted transform={{scale:3.2}} /></track>
</timeline>
```

**Spoken line.** `textAnimation={{preset:"per-word",duration:1.2}}` brings in whole words. For exact word timing use [synced captions](synced-captions.md).

**Chapter card.** `tracking-in` in, `fade` out, two seconds, with the room tone running through it.

**Letters one by one.** `per-letter` for a calm title, `wave` for a playful one, `scramble` for tech and data. See the list in [keyframes](../commands/keyframes.md).

**Bouncing sticker word.** `bounce-out` on `y`, with `scaleX` and `scaleY` squashing on the frame it lands.

## Essays, documentaries and explainers

- **Photo with depth.** Slow push with `scale` 1.0 to 1.08 over the whole shot, `ease-in-out`. Add a cutout of the person above it that moves a little more.
- **Document and highlighter.** Push into the page, then sweep a yellow rectangle with `blendMode="multiply"` and `cropRight` from 100 to 0 under the narrated words.
- **Map route.** Draw it in a [code graphic](../commands/code.md) with a path that grows, and move the camera with layout zoom.
- **Evidence board.** Place stills on one large board in a code graphic and fly between them with `expo-in-out`.
- **Focus on one part of a screen.** Layout zoom for the move, a `mask` with `invert` over a darker, blurred copy for the rest.
- **Sound first.** Start the next scene's sound 0.3 to 0.8 s before its picture, or let the old sound run over the new picture.
- **Quiet before the point.** Cut the music out half a second before the key line.
- **Freeze and introduce.** `plastic freeze ./demo.plastic clip --at 1.5 --hold 2` on the person, remove the colour behind them, and set the name beside them for two seconds.

## Texture and colour

- **Hand-made:** `posterizeTime={{fps:12}}`, film grain and a light `shake={{amount:2,frequency:12}}`.
- **Old tape or old screen:** `preset:vhs` or `preset:crt-screen` for a flashback, never for the whole video.
- **Print:** `preset:halftone`, `preset:duotone` or `preset:engraving` on a still between two moving shots.
- **One colour stays:** a `secondary` with an inverted hue qualifier and saturation 0.
- **Light leak between scenes:** footage on black with `blendMode="screen"`, brightest on the cut.

## Light, particles and sound

Popular reels add small overlays like these more often than any other effect, usually for under a second on a hit.

**Glint.** A `light-sweep` shader over a logo, title or product, 0.6 to 0.9 s long. Add `sparkles` where it ends.

```tsx glint.tsx
<timeline aspect="16:9">
	<track id="fx" kind="video">
		<shader start={0.2} end={1} shaderComposition={{template:"preset:light-sweep",params:{angle:25,width:0.2}}} />
		<shader start={1} end={2} shaderComposition={{template:"preset:sparkles",params:{density:0.5}}} />
	</track>
	<track id="v" kind="video"><clip src="./a.mp4" start={0} end={2} in={0} out={2} muted /></track>
</timeline>
```

**Impact lines.** `speed-lines` for 0.3 to 0.5 s around a hit, with its `center` on the face or the ball. `light-streaks` suits cars and night shots, `dust` suits calm sunlit ones, and `confetti` suits a win.

**Pulse with the music.** `plastic audio beats ./demo.plastic music --every 2 --pulse clip --amount 0.08`. Use it on one layer, not on all of them.

**Muffled, then open.** Music starts as if from the next room and opens on the drop: `lowPassKeyframes={[{time:0,value:300},{time:3.8,value:500},{time:4,value:18000}]}` on the music, with the last key on the beat.

**Ring out.** Cut the music hard on the last word and give that word `reverb={{mix:0.4,decay:2.5}}`. Leave two seconds of picture after it. See [audio](../commands/audio.md).

## Beyond Plastic for now

Plan around these, or prepare them in another tool: melting frames (datamosh), sliding time across the picture (slit scan), a camera solve that glues text into a moving 3D scene, tracking a flat surface with rotation and scale, and filling the hole behind a cut-out.

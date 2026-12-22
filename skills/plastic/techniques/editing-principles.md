# Editing principles

Follow these rules in every video, reel, launch film and motion graphic, unless the user asks for something else. They keep an edit in one piece and keep people watching. A recipe or a reference sets the look. These rules decide how it moves, cuts and sounds.

## Lock these before the first cut

Write five lines in `work/glue.md` (or in your plan if there is no `work/` folder) and check every scene against them. An edit falls apart when each scene invents its own answer.

1. **Idea.** One sentence: what the viewer should feel or know at the end.
2. **Sound.** The music or the voice, chosen first. It sets the length and the cut points.
3. **Look.** One background family, one or two typefaces, one accent color.
4. **Move.** One main way things travel, such as "slides left and settles", with one easing.
5. **Thread.** One thing that stays from scene to scene: a shape, a word, a position, a color or an object.

## The rules

### Pacing

- **Cut long tasks to their key steps.** Show the start, the step that matters and the result. Remove the wait between them.
- **Hold the big word for a beat.** After a fast run, leave the main word or number still for 0.6 to 1.2 s. People need about a third of a second for each word they read.
- **Slow down to read, speed up to travel.** Ramp a shot fast through the part with nothing to read, then slow when the words arrive.

### Beat and rhythm

- **Start each move early and land it on the beat.** The end of the move hits the beat, not the start. For a 0.4 s move and a beat at 2.0 s, start at 1.6 s.
- **Stop the motion on the accent.** When a horn, a drop or a hard consonant hits, everything stops with it.
- **Keep one beat across uneven cuts.** Shots can be long and short, but the sound under them keeps one pulse. Find it with the beats command in [audio](../commands/audio.md).

### Camera

- **Push in on the key words.** Move closer while the important words are said, then stop.
- **Pull back for scale.** Start on a detail and move out to show how big the whole thing is.
- **Follow the cursor.** In a screen recording the camera goes where the pointer goes, also from one tab to the next. Keep the pointer near the middle.

### Cuts

- **Match the shape across the cut.** End on a circle, start on a circle of the same size in the same place. This works for lines, faces and buttons too.
- **Pin one thing and swap the rest.** Keep the question fixed and change the app behind it. Lock the line and swap one word.
- **Carry the motion across the cut.** If a shot leaves to the left at speed, the next one arrives moving left at the same speed and then slows.

### Product demos

- **Show the click, then the result.** Never show a result without its cause. Give the click its own sound and at least 0.2 s before anything changes.
- **Frame the offer with the first shot.** End on the picture, place or shape you opened with, now with the offer in it.

### Motion design

- **Change the shape, keep the material.** One object becomes the next: the button becomes the card, the card becomes the window. Color, texture and corner style stay the same through the change.
- **Build the logo from the words.** Make the end mark out of parts already on screen instead of fading in a new picture.
- **Lead the eye with one color.** Only the thing to look at has the accent. Everything else stays neutral.

### Sound

- **Drop the sound before the reveal.** Cut the music for 0.3 to 0.6 s, then bring it back on the reveal.
- **Match the sound to the move.** A thing that crosses the screen has a sound that lasts as long as the move; set static `pan` when it belongs on one side.
- **Start the voice before the face.** Let the next voice begin 0.3 to 0.8 s before its picture.
- **Give each sound one job.** Keep to four or five sounds for the whole video, such as one click, one whoosh, one low hit and one riser. The same action always has the same sound.

## Build them in Plastic

**Land on the beat.** The beat is at 1.0 s. The title starts moving at 0.6 s, stops exactly on the beat, and holds. `expo-in` arrives at full speed on the last key. `expo-out` looks finished well before it, so use that when the beat starts the move.

```tsx land-on-beat.tsx
<timeline aspect="16:9">
	<track id="type" kind="video"><text start={0.6} end={2.2} textContent="FASTER" fontSize={260} fontWeight={800} keyframeTracks={[{property:"x",easing:"expo-in",keyframes:[{time:0,value:-1500},{time:0.4,value:0}]}]} /></track>
	<track id="v" kind="video"><clip src="./a.mp4" start={0} end={2.2} in={0} out={2.2} muted /></track>
</timeline>
```

**Carry the motion across the cut.** The first shot leaves to the left while it speeds up. The second arrives from the right and slows. The direction is the same on both sides.

```tsx carry-motion.tsx
<timeline aspect="16:9"><track id="v" kind="video">
	<clip src="./a.mp4" start={0} end={1} in={0} out={1} muted transform={{scale:1.3}} keyframeTracks={[{property:"x",easing:"expo-in",keyframes:[{time:0.6,value:0},{time:1,value:-280}]}]} />
	<clip src="./b.mp4" start={1} end={2} in={0} out={1} muted transform={{scale:1.3}} keyframeTracks={[{property:"x",easing:"expo-out",keyframes:[{time:0,value:280},{time:0.5,value:0}]}]} />
</track></timeline>
```

**Pin the line, swap one word.** The first words never move. Only the last word changes, in the accent color.

```tsx pin-and-swap.tsx
<timeline aspect="16:9">
	<track id="swap" kind="video">
		<text start={0} end={0.6} textContent="notes" color="#ffd400" fontSize={130} transform={{x:300}} />
		<text start={0.6} end={1.2} textContent="video" color="#ffd400" fontSize={130} transform={{x:300}} />
		<text start={1.2} end={2.4} textContent="music" color="#ffd400" fontSize={130} transform={{x:300}} />
	</track>
	<track id="line" kind="video"><text start={0} end={2.4} textContent="Made for" fontSize={130} transform={{x:-250}} /></track>
	<track id="back" kind="video"><shader start={0} end={2.4} shaderComposition={{source:"void main() { fragColor = vec4(0.07, 0.07, 0.08, 1.0); }"}} /></track>
</timeline>
```

**Travel, then read.** Four times the speed through the empty part, normal speed when the words arrive.

```tsx travel-then-read.tsx
<timeline aspect="16:9"><track id="v" kind="video">
	<clip src="./a.mp4" start={0} end={2} in={0} muted speedRamp={[{time:0,value:4},{time:0.6,value:4},{time:0.9,value:1},{time:2,value:1}]} />
</track></timeline>
```

**Voice before the face, and silence before the reveal.** Start the next `<audio>` 0.5 s before its clip. Split the music in two and leave a 0.4 s gap before the reveal, so that the second part starts on it. See [audio](../commands/audio.md) and [voice and sound](../commands/voice.md).

**Shapes that become other shapes.** Use one code graphic for the whole change, never two graphics with a cut between them. See the [motion kit](motion-kit.md).

## Check before you call it done

Render a sheet around every cut with [look](../commands/look.md), then watch a [preview](../commands/preview.md). Fix each "no".

1. Does every scene match the five lines in `work/glue.md`?
2. With the sound off, is it clear where to look in each second?
3. Across each cut, does at least one thing stay: position, shape, direction, color or sound?
4. Does each large move end on a beat or a word?
5. Can you read each line once at normal speed before it leaves?
6. Is there at least one still moment and one silent moment?
7. Does the end answer the first shot?

Do not use every rule in one video. Three or four that serve the idea are enough. The five locked lines and every check that fits the piece always apply. For ways to build specific effects, open the [edit playbook](edit-playbook.md). For type, color and layout, read [design taste](design-taste.md).

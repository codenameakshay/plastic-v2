# Recreate a reference video

Use this guide when the user gives you a finished video (a reel, an ad, a title sequence) and asks you to rebuild it in Plastic. Viewers compare the result with the original frame by frame. Most of the difference comes from timing, type, motion and texture, not from the idea.

## Study the reference before you build

1. Probe it: size, frame rate and **frame count**. Make the canvas the same size and fps. Make the project exactly as long as the reference, frame for frame, not rounded up to a longer length.
2. Find every event: each cut, each word that appears, each entrance and exit. Filmstrip the whole video, then look at consecutive frames (every 1/fps) around each event. Write down the frame number where each word starts and ends. A sheet at 0.25 s steps misses 1–3-frame timing.
3. Measure the layout at the key frames: position, scale and rotation of each element, the text size, and where the text overlaps the subject.
4. Describe each layer's role: subject cut-out, prop, background, texture, type. You will find a stock substitute for each one.

`filmstrip`, `grab_frame` and `look --against` decode the exact frame at each time, even for VP9 or H.264 files with few keyframes. Each filmstrip tile shows its time in the corner. If two sheets seem to disagree, check which tile you are reading before you suspect the decoder. You do not need a proxy or a reference track to get exact frames.

## Match the pictures

- Search [stock](../commands/stock.md) for each layer with concrete words for pose, clothing, material and angle ("man reclining on sofa in puffer jacket", "aged envelope red wax seal"). Look at the sheet and pick by silhouette and colour, not by topic. Try two or three phrasings for the main subject.
- Cut the subject and props out with `media cutout`. Match their size and placement to your measurements.
- Match materials: smooth paper stays smooth, aged paper stays warm. Do not use a heavy texture when the reference is flat. Grade a stock photo (CSS `filter` in a code graphic) to the reference colour instead of accepting its own white balance.

## Match the type

- Name each face by its category: geometric sans, handwriting, italic serif, condensed display.
- Search [fonts](../commands/fonts.md) in that category with `--sheet` and `--text` set to the real words. Compare the sheet with a crop of the reference word. Check the weight, the letter widths, and telling letters such as M, S, a and g.
- Install the weights you need, then match cap height, tracking and colour by measuring the reference frame. Handwriting is rarely pure black; sample it.

## Match the motion

- Put each reveal on its measured frame: per letter, per word, or as a write-on.
- Move the camera with transforms on one group, so the whole scene moves together. Match the start frame, end frame and easing of each move.
- Use [MotionBlur](motion-graphics.md) only on layers that move fast: whip pans, flying or falling layers, text exits. Keep slow pushes and pans sharp. Never switch a `filter: blur()` on and off to fake motion.
- When a scene ends, hide its layers. A finished scene left underneath shows through gaps in the next transition.
- For a transition that zooms through a surface, keep zooming until that surface fills the frame, then cut on the reference's cut frame.

## Match the look

- Sample the background colour at the centre and at the corners of the reference. Wide, smooth gradients band in 8-bit video, so add fine grain (a low-opacity noise layer) over them.
- Match how soft each layer is. A sharp cut-out over a soft background looks pasted on, so add a soft contact shadow and slight edge softness.

## Check against the reference

Run `plastic look ./demo.plastic --against ./reference.mp4 --at 0.5,3.1,7 --sheet compare.jpg` with the times of every event you wrote down, plus one frame inside each move. The sheet puts the reference above your frame. The JSON lists the times that are furthest off. Fix those times first, then check again. Before you export, confirm the frame count and that the audio is in sync.

# Speed ramps and freeze frames

A speed ramp is a list of rate keys in item seconds. The rate changes linearly
between keys and holds before the first key and after the last. In TSX it
prints as `speedRamp`, and `playbackSpeed` holds the mean rate. A ramp keeps
the clip's timeline length; the source it plays follows from the keys, and
`retime` refuses a ramp that plays past the end of the source.

```sh
plastic retime ./demo.plastic clip --ramp 0:1,1.2:0.25,2:1
plastic retime ./demo.plastic clip --interpolation blend
plastic freeze ./demo.plastic clip --at 1.5 --hold 0.5
```

`freeze` holds the frame shown at timeline second `--at` for `--hold`
seconds. The clip keeps its length, so it drops that much play from its end.
Frozen and reversed sound is silent. Each command is one undo step. A split
inside the hold leaves pieces that only hold that frame; they stay valid.

## Play backwards

`playbackDirection="reverse"` plays the same source range backwards. It works with a constant `playbackSpeed` or a ramp. The sound is silent, so add a sound effect for a rewind.

```tsx
<clip src="./a.mp4" start={0} end={1} in={0} out={3} playbackSpeed={3} playbackDirection="reverse" muted />
```

## Frames between source frames

`speedInterpolation` (or `--interpolation`) picks how slowed video makes the
frames between source frames:

- `nearest` shows the nearest source frame. Ties go to the later frame.
- `blend` mixes the two source frames around each output frame.
- `flow` draws in-between frames from optical flow (VideoToolbox, macOS).

Flow frames are built once and cached beside the proxies, in a folder such as
`demo.plastic-proxies/retime/`. `retime --interpolation flow` builds them, and
`look` and export build any that are missing before they render. Until they
exist, the editor shows `blend`. A changed source or ramp builds new frames.

```sh
plastic retime ./demo.plastic clip --ramp 0:1,0.5:0.25 --interpolation flow
```

MCP: `retime_media` takes `project`, `item`, and any of `ramp` (an array of
`{time, value}`), `freeze` (`{at, hold}`) and `interpolation`, applied as one
undo step.

## Morph cut over a jump cut

Set the `morph-cut` transition on the second clip of a jump cut. Both clips
must come from the same source and touch on the same track, and the first clip
must not have a `transitionOut`. Over the transition window the picture moves
by optical flow from the first clip's last frame to the frame where the second
clip resumes. Sound is not changed. `verify` reports a morph cut that cannot
render, and export refuses it.

```tsx
<clip id="take-2" transitionIn={{presetId:"morph-cut",duration:0.4}} />
```

## Interlaced sources

The media proxy command also builds a deinterlaced conform (`bwdif`, one frame
per frame) for a source that ffprobe reports as interlaced. Export, `look` and
the editor then decode the conform; the audio mix still reads the original.
`verify` warns about an interlaced source that has no conform.

```sh
plastic media proxy ./demo.plastic tape-01
```

## In the editor

The Speed section of the Inspector's Clip tab shows the clip's rate. For a
slowed video, Interpolate picks Nearest, Blend or Flow. Freeze frame at playhead
holds the frame under the playhead for the Hold time. The clip keeps its length.
A clip with a speed ramp shows its keys and a Clear ramp button. Clear ramp
leaves the clip at its average rate. The editor has no ramp curve editor. Write
the curve in TSX or with the retime command.

# Change the frame shape

```sh
plastic reframe ./demo.plastic --aspect 9:16 --out ./vertical.plastic
plastic look ./vertical.plastic --at 2,12,25 --sheet vertical.jpg
```

Use `--out` to keep the original project. Without it, reframe saves a change to the existing project.

Reframe fills the new canvas with untransformed background clips. In a layout slot, the slot fits the clip instead. If a clip moves into or out of a slot, reframe sets scale keyframes at the layout boundaries, including during transition pre-roll.

Reframe keeps existing clip transforms and transform keyframes. Use [undo](history.md) to restore the previous canvas and framing after an in-place reframe.

Inspect portraits, title placement, and captions after the change. Change individual item transforms with [source](source.md).

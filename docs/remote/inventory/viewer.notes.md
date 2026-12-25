# Viewer slice: notes

Paths are under `crates/plastic-preview/src/` unless given. Rows are in `viewer.tsv`.

## Surprising behaviour
- The viewer picture is at most 960 px on its long edge (`u6d_aspect.rs:10`). Export Frame and the toolbar snapshot save that small picture, not a canvas-size frame. "100%" zoom means 100% of it.
- Toggle loop does nothing without In or Out marks, although it says "Loop on" (`pro_transport.rs:78`).
- Play at the last frame plays one frame and stops. It does not rewind.
- I and O change meaning: with a source preview open they mark the source, otherwise the timeline (`pro_transport.rs:225`). Nothing clears source marks; Option-X clears timeline marks only.
- Space with a source preview open plays the timeline, which closes the source preview (`source_preview.rs:464`).
- Reverse jog is silent. It seeks by wall clock at 1x, 2x or 4x.
- The Mac plays sound only while its editor window is the active app (`audio_out.rs:137`). A phone in control of a background Mac hears nothing from it.
- Insert (W) ripples the target track only, so other tracks lose sync.
- A preview error blocks Play until a seek, an edit or Retry clears it.
- With the Caption tab open on a caption, `-`, `+`, `=` and `p` go to that tab before any shortcut (`panels.rs:995`).
- `app seek` truncates: `(at * fps) as u64` (`f1_seek.rs:4`). Checked numerically: at 30 fps, frame 123 sent as 123/30 lands on 122. Send the middle of the frame, (n + 0.5) / fps, or add a seek by frame number.

## Hidden modes
- Crop mode: hides the quality menu. It is cancelled silently if the selection changes, the item changes, or playback starts.
- Option on an edge knob crops without Crop mode, in screen axes; Crop mode works in source axes.
- Inline text, prompt, replace-clip, slot picker and read-only modes each take keys before the shortcuts (`main.rs:4166`).
- An animated property never changes its base value. `keyed_edit.rs:150` moves canvas edits into `look.keyframes` at the playhead. A phone must use the same function.
- Reduced quality (75%, 50%) affects only code graphics in playback.
- A sleeping project has no renderer. Play, a source preview or `plastic app wake` restores it.

## Edits that bypass Op
- Project aspect: `commit_snapshot` with a new `canvas` (`canvas.rs:718`, `main.rs:1867`). There is no Op for canvas size or fps.
- Slot edits: after `ops::apply`, `prune_replaced_slot_media` deletes generated slot clips and tracks (`main.rs:385`, `f4_layouts.rs:113`). The same Op sent through the CLI leaves them behind.
- Undo in the editor is a list of 100 project snapshots in memory. CLI edits go to disk and into a separate revision history; the open editor merges them in.

## What the live mailbox offers
- `.plastic/command.json` in normal builds: seek, play, pause, select, reload, sleep, wake, close, export, snapshot and chat commands. There is no command that applies an Op to the live, unsaved project. `editor_action` exists only in proof builds (`app.rs:307`).
- `.plastic/app.json` is refreshed at most every 250 ms, too slow for a scrubber or meters.
- It does not publish the preview error text, open crop or aspect state, or the preset preview.

## Data the phone needs
- Crop aspects: `u6d_crop.rs:14`. Project aspects and sizes: `u6d_aspect.rs:3`.
- Layout presets with slot rectangles: `crates/plastic-core/src/layout.rs:38` and `:64`. Zoom defaults: `:125`.
- Colour looks: `f4_presets.rs:17`. Swatches come from `plastic_core::color::apply_lut`.
- Playback speeds: `crates/plastic-core/src/preview_rate.rs:17`. Source speeds: `source_preview.rs:14`.
- Commands with ids, names, groups and keys: `x2_bindings.rs:60`; fixed ones: `project_menus.rs:347`.
- Item boxes for hit tests: `canvas.rs:94` (needs the text and caption painters, so run it on the Mac).
- Scope plots: `crates/plastic-render/src/scopes.rs:39`. Meter peaks: `audio_out.rs:428`.

## Overlap with other slices
- Toolbar play, seek and snapshot buttons, marker jumps, Library cards and the layout Inspector are listed here because their logic is in this slice's files.
- Left out here: ruler and overview scrubbing (`timeline_ui.rs:528`), save conflict banner (`panels.rs:1031`), interface zoom (`editor_zoom.rs`), and x2 commands for editing, tools, save and undo.

# Timeline slice: notes

Paths are under `crates/plastic-preview/src` unless a crate is named. In the TSV, a capital word in a JSON example (`ID`, `TRACK`, `PLAYHEAD`) stands for a value.

## Read this first
- **Edits stay in memory until Save.** Every edit marks the window dirty and writes only `.plastic/editor-recovery.json`. There is no autosave, and no CLI or MCP command saves an open window's edits.
- **`plastic edit` and `plastic set` are not the same as a GUI edit.** They write to disk at once and the open window merges the result (`main.rs:2099`). The merge adds no undo step, and it conflicts if the same item has unsaved changes. Rows say `partial:` for this reason.
- **The live channel is small.** `.plastic/command.json` accepts seek, play, pause, select (one item), reload, sleep, wake, close, export, snapshot and chat. Undo, redo, save, multi-select and `editor_action` parse only in a proof build (`app.rs:341-362`), so a phone needs new commands.
- **`plastic app seek` truncates.** `at * fps` is cut to an integer (`f1_seek.rs:5`), so `frame / fps` can land one frame early (frame 29 at 25 fps gives 28). Send `(frame + 0.5) / fps`.
- State is in `.plastic/app.json`, published at most every 250 ms: playhead, selection, zoom, scroll, marks, loop, tool, meters and the last notice.

## Edits that bypass Op
- `commit_snapshot` replaces the whole project as one undo step: delete track, remove silences, clean voice, remove music, split vocals, replace clip.
- Undo and redo swap whole snapshots. They are refused if they would change clips on a track that is locked now.
- Dropped files change `media` directly, then apply Insert (`main.rs:2331`). A watched `timeline.tsx` is merged and saved to disk (`workflow.rs:613`).

## Surprising behaviour
- Fit view, and any zoom below 1 px/s, turns off marquee, ripple, roll, slip, hand and zoom tools. The press acts like Select, so a Ripple drag becomes a plain trim.
- Clip drags and trims round to 1 ms, not to frames. Ripple, roll, slip and keyframe drags use whole frames and ignore snapping.
- Ripple delete cuts every track. Deleting a gap and removing silences move only their own track. Ripple delete does not move markers.
- One locked track with later clips blocks a ripple delete anywhere.
- A group drag never changes track. A trim on a multi-selection trims only the dragged clip.
- Hidden clips look the same as visible ones, except in Fit view.
- Markers have no add button (Shift+M only) and cannot be dragged. A phone could move one with `Op::Marker` and the same id.
- Zoom buttons keep the playhead still; the zoom keys keep the lane centre still. With the Caption tab open, `-`, `+`, `=` and `P` edit the caption instead.
- Loop does nothing until In or Out is set. Reverse play is silent repeated seeking.
- Esc is the only way to cancel a silence or audio job, and it cannot stop Clean voice.
- Cmd+R with no outside edit drops all unsaved edits and undo history without asking.
- Edit menu items send fixed keys (`text_commands.rs:18`). If the user rebinds Undo, Edit > Undo no longer undoes.
- Dropped files land at the playhead, not under the pointer.
- `src_in` patches: `speed` is left out of the JSON at normal speed, so a patch that sets only `speed.source_end` fails with `missing field rate`. Send `rate` too.
- An animated property ignores its base value. GUI edits write a key at the playhead; `plastic set` does not.

## Hidden modes
- Proof build plus `PLASTIC_PROOF_CAPTURE_ONLY=1` and `--no-activate`: enables proof commands and swaps the save panel for an in-window Save media dialog (`w2_media_save.rs:134`). Not user features, so no rows.

## Data the phone needs
- Shortcuts and command names: `SHORTCUTS`, `x2_bindings.rs:60`; user changes in `~/Library/Application Support/plastic/keyboard-shortcuts.json`.
- Transition presets and groups: `panels.rs:570`; default lengths: `plastic-core/src/motion.rs:272`.
- Title presets: `TITLES`, `browser.rs:163`. Label colours: `pro_timeline.rs:9`. Colour swatches: `u6d_picker.rs:47`.
- Named easings: `plastic-core/src/model.rs:574`. Preview rates: `plastic-core/src/preview_rate.rs:17`. Keyframe property names: `workflow.rs:116`.
- Installed fonts: read from the Mac when the font prompt opens (`panels.rs:1312`).
- Clip art: `.plastic/filmstrips` tiles and `KEY.peaks.json` peaks (`browser.rs:483`, `browser.rs:1597`). Missing-file state is only in the window's media cache.
- Copied clips and copied keyframes live in window memory only, with no file or command to read them.

## Left to other slices
Keys for Captions, Colour, Library, Export, Workspaces, Guides, Scopes, Chat, the command palette; the other Library source viewer controls; shortcut settings.

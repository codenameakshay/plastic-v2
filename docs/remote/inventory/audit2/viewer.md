# Viewer: second audit

Read from the code only; nothing was built or run. 156 inventory rows and 7 new ones (`+`) are in `viewer.tsv`.
Every request of this area has a handler with the same name on the Mac, and the parameter names match.
Phone paths start with `ios/`, Mac paths with `crates/`.

## Bugs

1. **Playing breaks when the phone is locked or another app opens.** The app may play in the background (`ios/project.yml`, `UIBackgroundModes: [audio]`), but the clock report that keeps the Mac sending comes from a display link, which iOS stops in the background: `ios/PlasticRemote/Model/Player.swift:368`, `ios/PlasticRemote/Model/Player.swift:382`. The Mac sends at most 3 s ahead (`crates/plastic-preview/src/remote/player.rs:25`), so the sound ends. The phone's clock runs on, so on return the playhead has jumped ahead by the time away, and the stall halves the saved bit rate (`ios/PlasticRemote/Model/Player.swift:409`).
   Trigger: play, lock the phone for 20 s, unlock. The source player has the same loop (`ios/PlasticRemote/UI/Canvas/SourcePlayerSheet.swift:204`).
   Fix: pause both players on `didEnterBackground`. Confirm on a phone; iOS may also suspend the app, and then it goes on from the old frame.
2. **A comparison can stay on with nothing that says so.** Canvas has switches for "Compare ungraded clip" and "Compare unstabilized" (`ios/PlasticRemote/UI/Panels/CanvasPanel.swift:191`, `ios/PlasticRemote/UI/Panels/CanvasPanel.swift:181`). Nothing resets them: `ios/PlasticRemote/UI/Canvas/ViewerModel.swift:357` is called only by these switches and by the hold buttons. The chip shows only while the chosen clip has a grade or something is stabilized (`ios/PlasticRemote/UI/EditorView.swift:377`).
   Trigger: switch on "Compare ungraded clip", close Canvas, select another clip. The picture, the scopes and "Save frame" stay ungraded. The Mac ends a grade comparison on release and after each edit (`crates/plastic-preview/src/main.rs:1976`), and the other one when nothing is stabilized (`crates/plastic-preview/src/main.rs:1977`).
   Fix: in `ViewerReactions`, call `setCompare(nil)` when the lead or the revision changes in grade mode, and when `hasStabilized` turns false.
3. **Changing the frame rate moves the playhead in time.** `ios/PlasticRemote/Model/Player.swift:101` keeps the frame number; the Mac keeps the time (`crates/plastic-preview/src/main.rs:1999`).
   Trigger: playhead at 10 s in a 30 fps project, Canvas, 60 fps: it is now at 5 s.
   Fix: when `canvas.fps` differs, set `frame` to the first frame at or after the old time, and seek there.
4. **Faster than 1× on a 50 or 60 fps project asks too much of the Mac.** `play` does not carry the speed (`ios/PlasticRemote/Model/Player.swift:313`, `crates/plastic-preview/src/remote/player.rs:70`), so the service draws and encodes every frame, up to 120 a second. The window halves the pictures above 60 a second (`crates/plastic-preview/src/playback_rate.rs:21`). `half_rate` is sent only on a slow network, and a Mac that is too slow does not lower anything.
   Trigger: 60 fps project with a few layers, 2×.
   Fix: send `half_rate` also when `rate != 1 && rate * fps > 60`.
5. **Crop goes on after the clip changed.** Any saved edit drops the draft (`crates/plastic-preview/src/remote/player.rs:295`), but the phone stays in Crop (`ios/PlasticRemote/UI/EditorView.swift:204`). The Mac ends Crop (`crates/plastic-preview/src/canvas.rs:890`).
   Trigger: move a crop edge, then tap Undo or have someone edit the clip at the Mac. The picture shows the saved crop, the handles show the draft, and Apply overwrites the newer crop.
   Fix: remember the clip at `beginCrop` and cancel when `doc.item(id)` or its lock differs; send the old crop with `edit.viewer.crop` and refuse on the Mac when it does not match.
6. **Old source marks apply to a new file.** `sourceMarks` is kept by media ID and never checked (`ios/PlasticRemote/UI/Canvas/ViewerModel.swift:206`). The Mac drops marks when the media entry changes (`crates/plastic-preview/src/pro_source_edit.rs:27`).
   Trigger: mark In and Out, relink the file, Insert: the wrong part goes in, or "Source range is empty".
   Fix: drop the marks of an ID when `doc.media[id]` changes.
7. **Scopes plus a comparison start a renderer for each plot.** `crates/plastic-preview/src/remote/viewer.rs:659` skips the kept picture, so `crates/plastic-preview/src/remote/viewer.rs:631` opens the project and its decoders each time, and the phone asks again as soon as it has the answer, up to ten times a second while playing (`ios/PlasticRemote/UI/Canvas/ScopesView.swift:66`).
   Fix: keep the player's compared picture too, marked with its mode and clip.
8. **The selection frame lies about the clip.** During a reverse shuttle it is drawn but never updated (`ios/PlasticRemote/UI/EditorView.swift:189`, `ios/PlasticRemote/UI/Canvas/ViewerModel.swift:307`). During a quick scrub each frame cancels the question before it (`ios/PlasticRemote/UI/Canvas/ViewerModel.swift:284`). It also ignores drafts of typed text and of Adjust sliders.
   Fix: hide the frame while `isMoving`; ask one question at a time and let the newest win, as the crop preview does; send boxes for the draft.
9. **Headphones and calls.** iOS empties the sound renderer when the output changes and interrupts it for a call. Neither `ios/PlasticRemote/Model/Player.swift:35` nor the source player listens for that, so sound can stay away, or the player can claim to play, until the next Play.
   Trigger: connect headphones while playing. Fix: restart from the current frame on `WasFlushedAutomatically`; pause on an interruption. Confirm on a phone.
10. **"Stop jogging" keeps 2×** when the speed came from the menu (`ios/PlasticRemote/UI/Canvas/ViewerModel.swift:583`; Mac `crates/plastic-preview/src/pro_transport.rs:180`). Reverse keeps it too, and Shuttle forward does not end Play In to Out (`ios/PlasticRemote/Model/Player.swift:56`).
    Fix: set the rate to 1 in the stop command and in `jogReverse`; clear `playsRange` in `jogForward`.
11. **A project that cannot open shows "Loading project…" for ever** under its error banner (`ios/PlasticRemote/UI/EditorView.swift:344`). Fix: no words while `editor.problem` is set.
12. **The timecode help is wrong:** it says the clock shows `1:02.15` (`ios/PlasticRemote/UI/Timeline/TimelineSheets.swift:672`); it shows `00:01:02:15`.

On both sides: "Save frame" writes the preview picture, 960 px on its long edge (`crates/plastic-preview/src/u6d_aspect.rs:8`), not the size of the canvas. That is parity, but a poor still.

## Gaps

By what they are worth to someone who edits on a phone.

1. **Smooth fast playback:** `rate-1-25`, `rate-1-5`, `rate-2` (bug 4), and `play-pause` in the background (bug 1).
2. **Colour by the scopes:** `scope-vectorscope`, `+scope-guides`, `scope-plot`. Draw the level lines and the six colour targets over the plot; positions are in `crates/plastic-preview/src/inspector_control.rs:122` and should come from the Mac. Keep ten pictures a second for the scope instead of three.
3. **Working on the picture:** `selection-outline` (bug 8), `crop-cancel` (bug 5), `text-open`: select all text when a title opens, so typing replaces "Title".
4. **Time:** `+playhead-keeps-time` (bug 3).
5. **Source player:** `source-fullscreen` (reuse the full screen of the viewer), `source-marks` (bug 6). Also worth doing: leave the player open after Insert, Overwrite and Append, as the Mac does.
6. **Recovery and messages:** `retry-preview` (let Retry send the project to the renderer again: `redraw_all` does it), `read-only` (bug 11, and lock the controls when the service itself cannot read the project), `status-notice` (show it in full screen and over sheets, and keep errors until they are tapped away).
7. **Transport details:** `jog-stop`, `jog-reverse`, `jog-forward` (bug 10), `transcript-seek` (pause, and select the caption alone).
8. **Meters:** the dB scale and the fall after a pause.
9. **Getting files in:** `drop-files`: take a drop on the picture and the timeline, and place it.
10. **Workspaces and commands:** `workspace-edit` (close scopes and panel in one step), `workspace-audio`, and the missing names in `palette-run` (new and other projects, import, the two conflict choices, the workspaces, the Zoom tool, the source edits).

Differs on purpose; decide, don't fix: `play-pause` starts again at the end, and `canvas-select` takes the item on top.

## Not checked

- How it feels or looks on a phone: touch targets, landscape, frame pacing, and bugs 1 and 9 on a real device.
- Colour looks, grade comparison, keyframes, captions and the export form beyond the point where this area opens them.

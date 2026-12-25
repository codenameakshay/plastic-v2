# Timeline audit

Read from the code only; nothing was built or run. The Mac and iPhone apps do not build on Linux. The state of each row, with its evidence, is in `timeline.tsv`.

Short paths: `ios/` is `ios/PlasticRemote/`, `remote/` is `crates/plastic-preview/src/remote/`, and other `.rs` files are in `crates/plastic-preview/src/`.

Every request that the timeline sends has a handler on the Mac, and the parameter names match on both sides. Every timeline sheet can be opened by tapping. What is left are wrong results and missing feedback, not missing tools.

## Bugs

1. **After Delete gap, the next Delete removes a clip that the user did not choose.**
   - Where: `ios/Model/Editor.swift:174-178`, `remote/timeline_tools.rs:705`.
   - Trigger: tap a gap before several clips, tap Delete gap. The reply names the last clip that moved, and the phone selects it, because nothing was selected. It is often off screen. Tap Delete again: that clip is gone.
   - The same code causes three smaller faults:
     - A ripple trim that shortens a clip leaves the last clip of the track selected (`remote/timeline_tools.rs:568`).
     - Split at markers selects one of the pieces (`:634`).
     - Detach audio selects the new sound clip (`:961`).
   - Fix: use `selected` from a reply only when the edit made or replaced a clip. In the four handlers above, return `None` as the selection.

2. **A late reply takes the selection back.**
   - Where: `ios/Model/Editor.swift:177`, called from `:212`.
   - Trigger: on a slow network, trim clip A, then tap clip B before the answer comes. The answer selects A again, and the next action hits A.
   - Fix: keep the selection from when the edit was sent, and apply the reply only if it is still the same.

3. **The upper part of a trim handle sets a fade instead of trimming.**
   - Where: `ios/UI/TimelineView.swift:533-547` and `:576-578`; drawn from `ios/UI/Timeline/TimelineArt.swift:349`.
   - Trigger: select a clip that has sound and no fade. Drag its white handle by the top 22 pt (about half of it at the middle track size). Dragging inwards adds a fade. Dragging outwards shows "This clip has no sound or the fade did not change."
   - The Mac puts the round handle inside the clip, past the trim handle (`timeline_ui.rs:2150`).
   - Fix: draw the knob at least 14 pt inside the clip, and take a fade only from touches inside the clip.

4. **A failed sound job says nothing.**
   - Where: `ios/UI/Timeline/TimelineStore.swift:365-375`. Only the Audio panel reads the result (`ios/UI/Audio/AudioModel.swift:279-291`), and it shows no job that ended while it was closed.
   - Trigger: More > Remove silences on a clip without silence, or Clean voice when it fails. The phone says "Looking for silences…" and then nothing. Only Background Jobs has the outcome.
   - Fix: when a `sound` job of this project ends, show its error, or `AudioModel.summary`, as a notice from one place in the editor.

5. **A tap can choose the wrong clip where clips overlap.**
   - Where: `ios/UI/Timeline/TimelineLayout.swift:137-153`. It takes the clip whose middle is nearest. The Mac takes the one drawn on top (`timeline.rs:262`).
   - Trigger: clip A from 0 to 100 s and clip B from 45 to 95 s on one track. Tap B at 52 s: A is selected. Blade, Slip and moves use the same test, so they change A too.
   - Fix: go through the range backwards and return the first clip that contains the time. Use the nearest one only when none contains it.

6. **Slip and Blade still trim at the edges of the selected clip.**
   - Where: `ios/UI/TimelineView.swift:576-578`. The handles are tested before the tool.
   - Trigger: choose Slip, select a clip, and drag within 30 pt of its edge, also on the clip beside it. The selected clip is trimmed. With Blade on, a drag on a handle trims or fades.
   - Fix: skip both handle tests when the tool is Slip or Blade.

7. **A transition preset can land on a cut far from the playhead.**
   - Where: `remote/timeline_tools.rs:159-163`, used at `:1291`.
   - Trigger: tap Fit on a long project, then Transition at cut and a preset. The reach is 12 pt at the zoom on screen, for example 24 s at 0.5 pt/s. The Mac stops at 0.5 s (`timeline_ui.rs:919`).
   - Fix: add `.min(Time::from_millis(500))` for the reach of 12.

8. **Cut can report an error although it worked.**
   - Where: `remote/timeline_tools.rs:719-725`.
   - Trigger: the connection drops after the Mac made the cut and before the phone has the answer. The phone sends the same edit again. The handler finds no clips and refuses before `session.change` can recognise the repeat.
   - Fix: remove the `count > 0` check there. `session.change` returns the first answer for a repeat, and a clip that is really missing still fails inside the edit.

9. **The answer can overtake the change it belongs to.**
   - Where: `remote/control.rs:77`, the `tokio::select!` in `serve`. Without `biased`, it picks at random when both an answer and an event wait.
   - Effect: the phone drops its own guess before it has the new project, so the edit flickers back for a moment, and a new clip is not selected because it is not there yet. Most likely while the connection is busy. Found by reading; how often it happens was not measured.
   - Fix: add `biased;` and put `events.recv()` before `replies.recv()`.

10. **Stop and reverse keep a speed from the speed menu.**
    - Where: `ios/UI/Canvas/ViewerModel.swift:565-585`. The speed goes back to 1x only if Shuttle forward was used while playing.
    - Trigger: choose 2x, play, then run Stop jogging. The next play is still at 2x. The Mac goes back to 1x (`pro_transport.rs:198`).
    - Fix: set `rate = 1` in Stop jogging and when reverse starts, and leave it alone in plain Pause.

11. **A fade that ends where it began shows an error.** Where: `remote/timeline_tools.rs:988-1003`. The Mac does nothing. Fix: when the clip has sound and the fade is the same, return the project unchanged.

12. **The timecode hint is out of date.** `ios/UI/Timeline/TimelineSheets.swift:664-672` says that the clock shows "1:02.15", but it shows 00:01:02:15. Both can be typed. Fix the text.

On the Mac itself: after a ripple trim that shortens a clip, the last clip on the track is selected together with the trimmed one (`main.rs:1837`, `pro_tools.rs:499`), so Delete removes both. Fix: run ripple edits with `edit_with_selection(op, true)`.

## Gaps

22 rows are partial and 1 is missing. Most valuable first:

**A. Keep the right clip selected (bugs 1 and 2).** `timeline.gap-delete`, `timeline.ripple-trim-start`, `timeline.ripple-trim-end`, `timeline.split-markers`, `timeline.detach-audio`

**B. Make a touch do what it looks like (bugs 3, 5, 6, 11).** `timeline.trim-start`, `timeline.trim-end`, `timeline.fade-in`, `timeline.fade-out`, `timeline.select-clip`, `timeline.tool-slip`, `timeline.tool-blade`

**C. Say how work ended (bugs 4 and 8).** `timeline.readout-notice`, `timeline.cut`

**D. Show what a keyframe is.**
- `+timeline.readout-lane`: put the clip's name before the property in the lane name, and show value and time in the keyframe sheet.
- `+timeline.lane-curve-state` (missing): tick the curve in use. `timeline.clip_info` already sends `ease_in_out` and the `ease` of each key.

**E. Small differences.**
- `timeline.transition-apply`: limit the reach (bug 7).
- `timeline.jog-reverse`, `timeline.jog-stop`: speed after a shuttle (bug 10).
- `timeline.replace-player`: add the -1s and +1s buttons that the source player in Media has.

**F. Different, but no work needed.** `timeline.move-clip`, `timeline.move-clip-track`, `timeline.move-selection`: an unsnapped drop lands on a whole frame, where the Mac allows any millisecond. The phone's way avoids gaps shorter than a frame.

These work but are hard to find on a phone: range select (hold a clip with Multi on), box select (hold an empty spot with Multi on) and Clean voice (More > Volume, fades & cleanup).

# Check the saved edit

```sh
plastic verify ./demo.plastic --json
plastic verify ./demo.plastic --fix-joins
plastic jumpcut ./demo.plastic --snap-joins
plastic verify-originals ./from-bundle.plastic
```

`verify` finds missing media, pending items, and timeline issues such as gaps, overlaps, or source overruns. It checks code graphics and shaders. A report with `ok: false` exits with status 1. Read the findings and inspect the relevant timestamps. Verification is a separate check from looking at frames or watching playback.

In projects with layout controls, the black-gap check uses the visible layers, their slots, and zoom. An empty or offscreen slot does not count as a gap if another layer covers part of the canvas. The check estimates coverage without decoding media or measuring pixel brightness.

## Check an edited range

Full verification can be slow because it runs Whisper at audio joins. After a local edit, add a range such as `--from-time 231.9 --to-time 234` to the verify command. Include some time on both sides of the edit to check the boundary joins. The start is included and the end is excluded. Omit either bound to leave that side open.

Verification checks overlapping items and audio join times in the range. It still loads and validates the full project. `--no-retakes` skips the Whisper retake scan and keeps the acoustic mid-speech check. The report's `scope` records the requested bounds and whether the retake scan was enabled.

Over MCP, pass `from_time`, `to_time`, and `no_retakes: true` to `verify_timeline` or `verify`. With `--fix-joins` or `fixJoins: true`, the range selects repairs in the original timeline. Repairs can move items after the range. After verifying, render a saved `preview` of the edit. Use live `look` only to inspect what is on screen in the open editor.

## Check a bundle before import

Run `plastic verify ./edit.bundle --json` on the saved bundle. The report lists items on missing tracks as errors and unused text and code media as warnings. It does not import the bundle, run code graphics, or change any files. `--fix-joins` is only for Plastic projects.

## Read the findings

```sh
plastic verify ./demo.plastic --json
```

Each finding gives a severity, a message, and a suggested fix. Item findings also give the item ID. Overlapping clips on one track and a black gap are warnings. A track gap of one frame or less is a warning too. To mark one as deliberate, such as a strobe frame, add a timeline marker named `gap-ok` (or `gap-ok: reason`) at the gap, within a millisecond of its start or end. Verify then reports that gap as `info`, leaves it out of the warning count, and `--fix-joins` does not close it. Markers are in the TSX `markers` attribute, for example `markers={[{"id":"m1","at":18.22,"name":"gap-ok: strobe"}]}`. A fractional `at` is seconds (`"at":"18.22s"` works too); a whole number is flicks (1/705,600,000 s), which is how plastic writes markers back, so write `18.0` or `"18s"` for whole seconds. The marker applies to every track with a gap at that time, so it is not tied to the base picture track. Reading past the end of a source is an error.

If the saved project contains a zero-length item, it fails to load. In that case, read the item ID and bad-span error on stderr. Neither check changes the project.

Plastic stores each item inside its track, so a saved Plastic item cannot
refer to a deleted track. If a reference-editor import names a missing track, the
import reports each detached item and writes no Plastic bundle.

## Read picture and sound warnings

- Text collisions compare the visible bounds of titles and captions at the same timeline time. A warning names both items when the overlap covers more than one fifth of the smaller block.
- The legibility check warns when rendered text is below 1.5 percent of the canvas height. It uses the font size after title auto-fit or caption preset sizing, then applies the item's scale.
- The b-roll check warns when opaque main video covers a cutaway over its whole span. It includes layout slots and zoom. It does not infer opacity through arbitrary effects.
- The music check reports gaps within the picture and a tail beyond the last picture frame. It checks audible Music and BGM tracks and generated music. It also checks standalone audio unless it has a dialogue, voiceover, or sound-effect label. It does not treat detached video audio as music without a label.
- Unused code media appear as warnings. The reference editor importer warns and drops unused legacy text rows. It imports referenced titles as inline text.
- The audio join check, the picture flash check and track gap repair skip a clip with a speed ramp. Each skipped clip gets one warning, such as `clip a has a speed ramp; the audio join check skipped it`.
- A pin whose clip is gone gets the warning `item <id>: pin targets missing clip <clip>`. The item stays at its own position.

`verify --json` puts these warnings in `findings`. Each warning gives a `severity`, `message`, and `fix`. The `item` field is null when a warning applies to a range or the whole project. Structural errors also appear in `problems`. The report includes the project `id`, the `errors` and `warnings` counts, and the combined `issues` list. Errors return exit code 1.

## Find and repair picture flashes

`verify` checks video clips shorter than 300 ms at cuts on the same track. It reports a `silent picture flash` when the audio is below −50 dBFS RMS and the source jumps at both cuts. Adjacent short clips from one continuous source span can form one flash. At the start of the timeline, Plastic checks only the outgoing cut.

Plastic can report a `framing pop` when the rendered transform, crop, or corner radius jumps at both cuts. The comparison uses keyframes at each cut. If a short clip shares continuous source footage and the same base framing with a neighbor, Plastic treats it as part of that shot. The check runs with `--no-retakes` and does not require Whisper. Clips with evidence of speech stay with the audio checks.

Read `picture_flashes` for the item, timeline span, duration, and proposed fix. With `--fix-joins`, Plastic can remove a silent picture flash and close the gap on all tracks. It splits graphics that cross the gap. It advances each right fragment's source offset so the graphic stays in sync with the voice.

If a split code graphic ends within one frame of a cut from an inset camera to full screen, Plastic can extend the graphic to the cut. The repair uses the project frame rate unless you set `--fps`. For a framing pop, Plastic copies the next clip's transform, crop, and corner radius without shifting the timeline.

Read `fixed_picture_flashes` for applied repairs and their exact timeline changes in seconds. A finding with a `kept_reason` needs manual review. Plastic reports keyframed clips but does not repair them. The range flags select repairs by the clip's start time on the original timeline. Plastic does not remove part of a source-contiguous flash. Undo once to restore the saved edit before all repairs.

## Check caption placement

Save this example as `captions.tsx`. The second caption sits entirely outside the picture.

```tsx captions.tsx
<timeline aspect="16:9">
	<track id="captions" kind="caption">
		<caption id="inside" start={0} end={1} captionText="In frame" captionPosition="center" transform={{x:0}} />
		<caption id="outside" start={1} end={2} captionText="Out of frame" captionPosition="center" transform={{x:5000}} />
	</track>
	<track id="picture"><clip id="main" src="source" start={0} end={3} /></track>
</timeline>
```

```sh
plastic source apply ./demo.plastic captions.tsx
plastic verify ./demo.plastic --json
```

The report warns about `outside`, not `inside`. Plastic samples the middle of each displayed caption span. The report distinguishes a caption that extends beyond an edge from one that sits entirely outside the canvas.

## Remove an unused code graphic record

The report warns when no item uses a code media record. If the edit no longer needs the graphic, apply the saved TSX to remove that record.

```sh
plastic verify ./demo.plastic --json
plastic source apply ./demo.plastic timeline.tsx
plastic verify ./demo.plastic --json
```

The apply keeps code media records that the timeline still uses.

## Mid-speech joins

Plastic checks the cut-in and cut-out of each audible item, including a video clip's embedded audio or its `audioSrc` override. A source-contiguous split is not a cut. The energy check can also flag music or other sustained sound.

Each entry in `joins` gives the item, side, timeline time, and source time. A suggested `fix` gives the new source boundary and the length of the extension before any silence trim. A repeated fragment has its source span under `mid_cut_repair`. Do not apply these proposals as standalone `trim_start` or `trim_end` operations. That would leave the surrounding edit in place. Read `join_check_errors` for media that Plastic could not check.

`IN_MID` means that both 30 ms source windows beside an in-point exceed about −42 dBFS RMS. Plastic raises the threshold in noisier recordings. Near a quiet point, full verification compares short Whisper transcripts of the original, trimmed, and restored head. It proposes a trim if the removed fragment repeats the preceding word. It proposes a restore if the extra source audio completes the first word without changing the rest. Otherwise it reports why it kept the cut. If the model or quiet point is unavailable, the existing join rules still apply to edges that pass their acoustic checks. With `--no-retakes`, Plastic skips the short transcript comparison unless you also use `--fix-joins`.

MCP `verify_timeline` returns the same ripple proposals. They are not raw operations for `apply_timeline`. Pass `fixJoins: true` to apply the repair with its ripple.

After you remove fillers or retakes, run `verify`. Use `verify --fix-joins` or `jumpcut --snap-joins` to restore whole words in one undo step.

Plastic can rejoin both edges of a flagged filler splice. Both edges must still match the recorded source range. If the repair also needs to join a picture cut, that cut must have its own record. Recorded retakes stay cut.

For other cuts, Plastic first tries to extend the clip to a clean gap within 1.5 source seconds. It uses the next gap for a cut-out and the previous gap for a cut-in. If source-anchored word timings exist, Plastic uses them to keep the whole word. A gap must contain at least 30 ms quieter than −38 dBFS. The new cut must pass the speech check. This is separate from the ±250 ms search for filler and retake removal.

An extension cannot reopen a recorded filler or retake span or repeat text at the neighboring clip edge. If the local transcript does not confirm a suspected tail, Plastic compares padded 1.6-second edge windows with Whisper. A cut-in after a source skip longer than 1.05 seconds needs local transcript confirmation before Plastic restores it.

If this does not fix the join, `--allow-heal` permits Plastic to rejoin adjacent clips on the same track. They must use the same recording and have a source gap of at most 1.05 seconds. This can restore deliberately deleted material. Ask the editor to approve the restoration before you use this option. The MCP option is `allowHeal: true`. The `healed_joins` report gives the restored source range, transcript words in that range, and the removed mid-speech edges.

If those steps do not fix the join, Plastic can restore the rest of a source-anchored word. It adds a 20 ms pad and checks for low energy at or beyond the padded word boundary. The extension cannot exceed 2.5 source seconds. If the cut still measures as mid-speech, Plastic applies a short fade where possible. This appears in `faded_joins`, not `fixed_joins`. Verification still reports the mid-speech source boundary.

The repair extends items that span the join and moves later items on all tracks. Caption words that start at or after the join move with the ripple. When restoring a tail, Plastic can absorb measured silence at the next clip's head without changing surrounding layers. The `trimmed_head` field gives that source range and its silence level. If the tail itself repeats the next clip's first word, Plastic uses the same transcript comparison and ripple guard as for repeated heads.

Each applied repair reports `restored_seconds` for the clip extension and `added_seconds` for the net timeline change. For an `IN_MID` repair, `fixed_joins` also reports the exact source span and signed ripple. A trim closes the gap and leaves the surviving caption words and picture in sync. If the ripple would remove another clip or change a timed caption word, Plastic keeps the cut. The full report gives `ripple_seconds`, `duration_before`, and `duration`. Review the `kept_reason` on any remaining join before export.

`export` and `render` warn about joins without refusing to encode. Their JSON reports include `joins` and `join_check_errors`.

## Compare the edit with the caption script

Add `--script-diff` to verify the spoken edit against its timed captions. Use `script_diff: true` over MCP. The check renders the audible timeline mix and runs Whisper twice: once over the whole mix and once in roughly 25-second chunks split at quiet points. It is opt-in because both passes take time. It still runs if you use `--no-retakes`.

Read `script_diff` for words heard in the edit but missing from the caption script. Each insertion reports its timeline span and the passes that heard it. These spans are proposed cuts. They can be false starts or repeated words. Plastic reports an exact duplicate of the words immediately after it, but does not apply any script cut, even with `--fix-joins`.

Use timed, hand-corrected captions as the script. Without timed caption words, Plastic reports that it skipped the comparison. For a time range, the check still uses the full mix and script for context, then reports proposals that overlap the range.

## Repeated takes at jump cuts

With a local Whisper model, `verify` reads both sides of each jump cut independently. A `retake/duplicate at join` warning means that both copies play in the edit. It gives the edit time, repeated words, and both source ranges.

At a forward cut in the same recording, `later take available` identifies an alternative in the skipped source. The warning shows where an internal pause lasts more than one second or which words differ from the played take.

These findings are separate from mid-speech joins. `--fix-joins` does not select a take. Run `jumpcut --retakes --dry-run` to review the choice before you change the edit. Both commands reuse the same window cache.

`verify-originals` compares the files recorded in the reference editor import provenance against the saved fingerprints. It does not modify the bundle.

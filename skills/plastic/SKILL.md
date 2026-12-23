---
name: plastic
description: Edit and inspect local video projects with the plastic CLI or MCP server. Use for .plastic projects, bundle imports into plastic, timeline cuts, captions, grades, graphics, audio, and exports when the user asks to work in plastic.
---

# Plastic video editing

Plastic reads and writes a local `.plastic` folder. `project.json` is the saved state. Use the CLI or MCP to edit it. Do not edit the JSON on disk. Commands accept a project path or a unique folder name in the library. Read `plastic docs` for the topic index.

CLI and MCP project writes refuse when an open editor has an older, different, or unverified build. The same refusal covers timeline, transcript, and other shared project saves. Restart Plastic to update, or close the editor and retry; do not bypass the guard or edit project files directly. MCP reports the refusal as a tool error.

## Follow the editing principles

Before you cut a video or make a motion graphic, read [editing principles](techniques/editing-principles.md) and follow them unless the user asks for something else. Lock the idea, sound, look, main move and thread first. Run its check before you call the edit done. Skip it for a small fix such as a trim, a typo or a level change.

## Edit and check

1. Find the project with `plastic project list`. For a bundle, import it into a new Plastic folder and leave the original alone.
2. For a local edit, print a time or track excerpt first. Read its `plastic:rev` header and the items around the edit.
3. Keep existing item IDs. Edit the relevant properties or insert new items. A placeholder marked `pending` reserves a place for media or graphics you still need to make. Keep its ID when you fill it and remove `pending`.
4. Check the edited file before applying. Use `--expect-rev` to stop if the project changed since you read it. Over MCP, pass exact text replacements and the printed revision to `check_timeline` and `apply_timeline`.
5. Read the applied operations and conflicts. Run [verify](commands/verify.md) over the edited range. Check the saved edit with a [preview](commands/preview.md) of that range. Use live `look` only for the open window.
6. Fix every mid-speech join before export. Use `plastic verify ./demo.plastic --fix-joins` or `verify_timeline` with `fixJoins: true` to restore whole words and ripple the edit in one undo step. Listen to any join that Plastic kept unchanged, then edit and verify again.

For a new clip or graphic, apply the placeholder first. It reserves the time but draws nothing and blocks export. Print the timeline again, then check and apply the filled item as a separate revision.

In Chat, run one direct `plastic` command at a time with the absolute project path. Do not use `cd`, shell redirects, pipes, or chains. Instead of Grep, use `print_timeline` with `grep`, or the `--grep` option of [source print](commands/source.md). Use the time and track filters in [source](commands/source.md) to narrow the result. Treat excerpts as read-only. Use exact replacements with the printed revision when applying over MCP.

When the editor is open on a matching build, saving a literal edit to the project's own `timeline.tsx` applies it as one undo step. Keep the current `plastic:rev` header. If the editor reports a stale revision or an overlap with unsaved edits, print the current timeline and reapply your changes. For grade fitting, any other TSX file, or edits made with the editor closed, use `source apply` or MCP `apply_timeline`.

```tsx pending-title.tsx
<text id="opening" name="Opening title" start={0.5} end={2} pending />
```

After the print command, change the title text in `timeline.tsx`. Keep its ID. Replace `0123456789ab` with the value in the `plastic:rev` header before you apply. If the guard rejects the edit, print the latest timeline and reapply the change to the current item.

```sh
plastic source print ./demo.plastic --tsx > timeline.tsx
plastic source check ./demo.plastic timeline.tsx
plastic source apply ./demo.plastic timeline.tsx --expect-rev 0123456789ab
plastic verify ./demo.plastic
plastic look ./demo.plastic --at 0.5,3,7.5,12 --width 640 --sheet review.jpg --out edit-frames
```

Use times that show the changed title and a nearby unchanged shot. See [source](commands/source.md) for the merge rules and literal TSX.

## Read the timeline

- The first track draws on top. Put titles and captions above the video they should cover.
- `start` and `end` are timeline seconds. `in` and `out` are source seconds. `src` takes a media ID, name, or file path. Use IDs when file names repeat.
- Use `<clip>` for video, `<image>` for stills, `<audio>` for sound, `<text>` for titles, and `<caption>` for text with word timings. Read [source](commands/source.md) before writing other elements.
- For motion, read [keyframes](commands/keyframes.md) and [transitions](commands/transitions.md). To choose how to cut a reel, montage, essay or ad, read the [edit playbook](techniques/edit-playbook.md).
- For animated titles and overlays, read [motion graphics](techniques/motion-graphics.md) and [code](commands/code.md). For Three.js, read [3D scenes](techniques/3d-scenes.md) and [3D scene templates](techniques/3d-scene-templates.md). For pixel effects and matte-aware grading, read [shader](commands/shader.md). To rebuild a finished video the user gives you (a reel, an ad, a title sequence), follow [recreate a reference](techniques/recreate-a-reference.md). For fonts beyond those on this Mac, use [fonts](commands/fonts.md).

## Make visual explainers

For code walkthroughs, animated graphs, equations, and shape morphs, read the [motion kit guide](techniques/motion-kit.md). Use the recommended `-v2` IDs at the top of `plastic motion list` or MCP `list_motion_templates` for new graphics. Start custom `plastic/motion` graphics with `Scene.editorial`. Keep the original IDs and imports when revising saved graphics unless the user asks to change their look.

Before making or placing a graphic, read [design taste](techniques/design-taste.md). Follow its links to the design skills under this installed skill's `design/` directory. Render a contact sheet with the `--sheet` option of [code check](commands/code.md). Review hierarchy, accent, contrast, density, and motion purpose. Revise once before placing.

## See and hear

Use [media](commands/media.md) to inspect unedited footage and [look](commands/look.md) to check composited frames. Sample before and after cuts. A contact sheet shows a sequence, but it does not prove smooth motion. If the project is open, [app context](commands/app.md) reports the playhead and selection.

```sh
plastic media probe ./demo.plastic interview
plastic media filmstrip ./demo.plastic interview --count 8
plastic media grab ./demo.plastic interview --at 12.5
plastic audio transcribe ./demo.plastic interview --format words
plastic audio search ./demo.plastic "the plan"
plastic audio loudness ./demo.plastic
plastic audio sync ./demo.plastic screen camera
```

Read [audio](commands/audio.md) for silence, levels, and processing. Use [synced captions](techniques/synced-captions.md) to build captions from speech, [behind-subject compositing](techniques/behind-subject-compositing.md) to put text behind a person, and [audio reuse](techniques/audio-reuse.md) to fit a source recording into the mix.

## Hearing

Transcribe the source first. Search reports source times and the corresponding timeline times for each placed excerpt. Captions reuse the stored words and follow the cuts, so do not caption an untrimmed source by copying its timestamps. Silence and levels on a named media file use its source clock.

```sh
plastic audio transcribe ./demo.plastic interview --format words
plastic audio search ./demo.plastic "the plan"
plastic audio captions ./demo.plastic --apply
plastic audio silence ./demo.plastic interview
plastic audio levels ./demo.plastic interview --points 100
```

Use `jumpcut --fillers`, `jumpcut --retakes`, or MCP `remove_words` to remove speech. Do not write scripts that cut at transcript timestamps. Run [verify](commands/verify.md) after word removal and fix each mid-speech join before export.

## Add sound and color

- [Voice and sound](commands/voice.md) covers narration (macOS voices, or natural ElevenLabs voices with `--engine elevenlabs`) and local music and sound effect presets. They place audio on the timeline. Check the result against the existing speech level.
- If peaks prevent louder speech, use `plastic audio compress ./demo.plastic interview --replace` before normalizing the mix. The command keeps the original recording.
- For a grade, follow **Fit a reference grade** in [color grading](techniques/color-grading.md). Compare representative frames before and after. Use the reference file directly instead of adding it to the project.
- Use [download](commands/download.md) for existing footage links, [stock](commands/stock.md) for stock photos, video and CC audio, and [capture](commands/capture.md) for web stills. Use material the user has permission to edit.

## Share the result

The [app commands](commands/app.md) target a specific open project. Do not start a window or move the human's playhead unless it helps the task. When `look` can read the open editor, it shows live edits. Its JSON reports `rendered_state: "live"`; if no editor replies with a matching snapshot, it reports `"saved"`. CLI `preview` and `export` use the saved project even when a window has unsaved changes.

Live playback can use the supported preview rates `1`, `1.25`, `1.5`, and `2`; omit the rate to preserve that editor session's current playback speed. This changes preview playback only, not project timing or export speed.

## Show the edit without the app

If the user cannot see the editor, render the changed range with [preview](commands/preview.md). Attach the returned MP4 or link the actual file if the chat cannot play attachments. Use [export](commands/export.md) when the task calls for a deliverable.

```sh
plastic preview ./demo.plastic --from 0.25 --to 1.25 --out edit-review.mp4
```

Use the actual time range of the edit. Attach `edit-review.mp4`, not the project folder or the contact sheet.

A bare CLI export uses 30 fps. For delivery, pass `--fps` explicitly; use `--fps 60` for the user's YouTube projects. In the editor's Export dialog, use a YouTube 60 fps delivery preset or choose Same as project to keep the canvas dimensions and frame rate. MCP `export_video` keeps the canvas frame rate unless you set `frameRate`.

Keep unrelated tracks and user changes intact. Never call a frame check proof of audio quality or playback. Report what changed in timeline terms, including any checks you could not run.

## Habits

Make small, anchored edits. Review the operations before applying; a `remove` or delete you did not intend means a line went missing. If you already applied it and no newer changes need preserving, use `plastic undo ./demo.plastic`, then print again to recover both the item and its ID before retrying.

Use the same source transcript for search and captions. Recheck their timeline times after trimming or moving a clip; the source times stay fixed.
The editor reuses source words for unchanged media when it creates captions. It places the words at their current timeline times.

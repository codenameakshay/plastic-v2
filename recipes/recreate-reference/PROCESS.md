# Recreate a reference: the round checklist

Read `plastic docs recreate-a-reference` first. It explains how to study, match and check a reference; this file is
the order of work and the checklist for each round. Keep every note in the project's `work/` folder.

## Rules that hold every round

- Follow the user's `rules` input exactly, and restate it at the top of `work/shotlist.md`. The usual rule:
  **stock photos and stock video only, never AI-generated images or video**, not even as a base for edits.
- Match the reference **frame for frame**: the same size, fps and frame count. Not rounded, not one frame long.
- Keep a change only if `look --against` shows the frames got closer. Never "improve" what already matches.

## Round 0: study (no building yet)

1. `plastic probe <reference>`: width, height, fps, frame count, audio. Create the project at that size and fps.
2. Add the reference as media. If the rules allow its audio, place it now; otherwise voice or source the audio
   (`plastic voice --engine elevenlabs`) and match its timing.
3. `plastic transcribe <project>` (or `plastic audio transcribe <project> <reference media> --format words`) for every word time.
4. Filmstrip the whole video (MCP `filmstrip`, or `plastic look <project> --range 0,<D> --every 0.25 --sheet
   work/strip.jpg` with the reference on a track), then read consecutive frames (every 1/fps) around each event with
   MCP `grab_frame`.
5. Copy `recipe/shotlist.md` to `work/shotlist.md` and fill it in: one row per shot, every event with its frame
   number, every layer with its role and its stock substitute.

## Each build round

1. Pick the next scene from the shot list (biggest visual gap first after the first pass).
2. Find stock for each layer: `plastic stock "<subject action angle>" --video --aspect tall` for anything that moves,
   photos for still props. Look at every contact sheet (`--sheet`). Try three phrasings for a hero subject.
3. Build the scene as one code graphic per scene, camera moves as transforms on one group. Use `matte: true` to cut
   people out of video, `plastic media cutout` for stills.
4. Add `MotionBlur` (from `plastic/motion`) where the reference smears a fast move, and a short `filter: blur()`
   ramp where it pulls focus. Match textures (paper, grain, halftone, vignette) and grade each layer toward the
   reference with CSS filters.
5. `plastic code check <file> --width <W> --height <H> --duration <s> --sheet <png>` and look at the sheet.
6. `plastic look <project> --against <reference> --at <every event time in the scene> --sheet work/cmp-<scene>.jpg`.
   Fix the worst times first. Keep the change only if SSIM rises and the sheet looks closer.
7. Tick the scene's row in `work/shotlist.md` with the frames you checked.

Optional: `templates/onion-skin.tsx` on the top Graphics track overlays the reference at 50% opacity with a frame
counter and thirds lines (use `plastic look --against <reference>` for exact diffs and SSIM). Hide or delete it before
you verify or export.

## Before export

- [ ] Every row in `work/shotlist.md` is ticked, with its checked frames.
- [ ] `plastic look --against` at every event: no frame more than a frame or two late.
- [ ] The rules hold: no generated media in the project (`plastic media list <project>`).
- [ ] Any onion-skin overlay is hidden or deleted.
- [ ] `plastic verify <project>` is clean.
- [ ] Export at the reference size and fps, e.g. `plastic render <project> -o work/rebuild.mp4 --bitrate 12`, then
      `plastic probe work/rebuild.mp4`: the frame count equals the reference's.

## Report

List every Plastic gap or bug you hit (a missing tool, a wrong render, a slow step), with the command and what you
expected. Keep this list in `work/gaps.md` as you go.

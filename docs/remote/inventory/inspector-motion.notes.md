# inspector-motion: notes

Paths are under `crates/plastic-preview/src/` unless given. Row ids are in `inspector-motion.tsv`.

## Scope
- `panels.rs` has no marker controls. They are in `editing.rs` and `timeline_ui.rs`, and are listed here.
- `panels.rs` parts left to other slices: conflict banner (1031), layout (1112, 1457), flip and anchor (1350), blend (1380), built-in effects and hide selection (1426), Colour tab (2181), grade actions and LUT (2368), export (2591 on). The X, Y, Scale, Rotate, Opacity and Blur fields are also left out.
- Rows for keyframe lanes, shader controls, the colour picker, add title, mute, detach and markers come from files outside the list. Remove duplicates when merging slices.
- `m5_motion_inspector.rs`, `f3_preview_mattes.rs`, `gui3_subject_reports.rs` and `d1b_audio.rs` hold only tests. `graphics.rs`, `native_audio.rs`, `native_pitch.rs` and `d1b_snapshot.rs` have no controls.

## Reading the route column
- `plastic edit --ops -` accepts every `Op` variant, although its help text names only five.
- `plastic set` and `plastic edit` change the saved project as a new revision. The window holds unsaved edits and its own undo history, so a phone needs a live channel into the window for unsaved work and undo.
- `plastic set` takes one item. For a multi-selection use `plastic edit` with a `batch`.
- Times in patches are flicks (705,600,000 per second) or strings such as `"0.5s"`.

## Edits that bypass Op
- `commit_snapshot`: template parameters, audio clean-up and stems, relink (`motion_inspector.rs:257`, `w2_audio_menu.rs:230`, `relink.rs:223`).
- Direct change plus a history push: graphic source and assets (`workflow.rs:1038`, `:1152`), transcription (`caption_jobs.rs:559`).
- Swaps the project with no new undo step: "Only this one" (`gui2_caption_presets.rs:109`).
- Writes to disk by itself: `timeline.tsx` live apply (`workflow.rs:655`) and subject mattes (`code_mattes.rs:64`).
- No Op can change the media table, so graphic source, assets and stems need a new Op or a snapshot call.

## Surprising behaviour
- Regenerate captions replaces every item on the first caption track, including hand edits. After a model download the same job adds a new track instead.
- Transcribing in the window does not write the project's `transcript.json`, so `plastic search` can miss those words.
- Preset scope starts at All captions, so the first preset tap restyles every caption.
- `subject_preset` (`gui2_caption_presets.rs:8`) knows only the older ids. Choosing `landmark-v2` and similar ids in the window does not put captions behind the subject; the CLI's `behind_subject_preset` (`plastic-cli/src/main.rs:2343`) strips `-v2` and does.
- A field with keyframes writes a key at the playhead, not the base value (`keyed_edit.rs:150`).
- Pan, EQ, other audio effects and speed change every selected clip. Volume, fades and reverse change only the primary clip.
- Transitions have no None button: step the arrows to `none`. A transition on a cut edits both clips.
- Turning EQ off deletes its bands. Volume keys override the volume field, which still looks editable.
- Source edits of a shared graphic change every clip using it. Template parameter edits split off a copy.
- Graphic edits wait for lint and draw checks. A second edit during a check is refused.
- Speed ramps, volume keys, low-pass keys and cubic-bezier curves can be seen but not edited in the window.
- Only Esc cancels audio clean-up. Stem separation needs `plastic audio separate --setup` first; the window cannot run it.
- Job state is one text string, `Preview.note`, published as `status` in `.plastic/app.json`. Failure types are found by matching that text.

## Hidden modes
- On the caption General tab, `-`, `+`, `=` and `P` change words per line and position instead of their timeline actions.
- `no_activate` proof windows replace the system colour dialog with a text prompt and restrict file paths.

## Data the phone needs
- Caption presets (44 ids): `plastic_render::caption::preset_ids`. No command lists them; an unknown `--preset` prints them in its error.
- Transitions: `transition_groups` (`panels.rs:570`), `plastic_core::motion::TRANSITIONS`, `default_duration`. Title animations: `TITLE_ANIMATIONS` (`motion_inspector.rs:20`).
- Curves: `Easing::NAMED`. Keyframe labels: `PROPERTIES` (`workflow.rs:116`); base paths: `PATHS` (`keyed_edit.rs:13`).
- Motion templates and schemas (21): `plastic motion list` or MCP `list_motion_templates`.
- Bundled shaders (50): `assets/shaders/catalog.json`. The reference list needs the reference editor on the Mac.
- Speed ramps: `RAMPS` (`fx_sound.rs:69`). Title styles: `TITLES` (`browser.rs:163`). Colour swatches: `SWATCHES` (`u6d_picker.rs:47`).
- Fonts: families installed on the Mac, from gpui `all_font_names`. No command lists them.
- Voices: no control in this slice uses them (`plastic voices` lists them).
- Speech model state: `plastic doctor --json`, `whisper_model.present`. Subject detection state is not published.

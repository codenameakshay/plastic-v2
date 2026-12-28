# inspector-look notes

Paths are under `crates/plastic-preview/src` unless a crate is named.

## Behaviour that will surprise a phone client
- Animated values: when a property has keyframes, the renderer ignores its base value. The Inspector shows the value at the playhead and edits write a key there (`keyed_edit.rs:150`, `:135`). `plastic set` on the base value changes nothing visible.
- Such an edit is refused when the playhead is outside the clip, so the phone must send its playhead with the edit.
- Multi-select is uneven (`inspector_control.rs:500`). Batched: opacity, blend, blur, most title styling, all of `look.fx`, audio effects, speed, stabilize, visibility. Primary clip only: position, scale, rotation, font size, picture corner radius, volume, fades, colour sliders.
- A primary-only edit also collapses the selection to that clip. Paste and Reset grade do act on every selected clip.
- Colour wheels on clips live in `/look/grade`. The renderer ignores `/look/color/wheels` on clips (`plastic-render/src/export.rs:809`); only adjustments use wheels inside their colour object, at `/grade/wheels`.
- "Hold to compare" shows for a graded adjustment but does nothing (`u1_inspector_preview.rs:4` handles only items with a look).
- Only the topmost effect layer is rendered at a time (`plastic-core/src/plan.rs:271`), yet every click on Grain, Vignette and so on adds another layer.
- Transitions have no Remove button here: step the preset arrows to `none`. An edit at a cut must patch both clips.
- Stabilize status, report and "Analyse" use the similarity model only (`plastic-media/src/stabilize.rs:163`, `:208`). With Perspective chosen the panel can say "Analysed" while the viewer fails and offers "Re-stabilize".
- Turning Stabilize on also starts a job. Corner pin, Motion blur and Tilt exclude each other.
- A clip at normal speed stores no `speed` object, so a patch such as `{"speed":{"reverse":true}}` fails without `rate`.
- Patches merge objects and replace arrays. To replace a tagged object (key, mask shape, LUT) send null first, in one `batch`.
- The grade clipboard is in memory, is not the macOS clipboard, and drops `.cube` LUTs between projects.
- Esc closes the Blend dropdown but not the Grade actions or fade curve menus.
- "Browse shader presets" runs the CLI inside the reference editor's app; use the bundled catalogue instead.

## Hidden modes
- Legacy export buttons appear only under the GUI proof harness (`main.rs:4633`). Background proof windows skip native panels.
- `EditorAction` in the app mailbox (`activate_control` and others) needs a proof window (`editor_actions.rs:13`), so it is not a remote-control route. The normal mailbox has seek, play, pause, select, reload, sleep, wake, close, export and chat, but no edit command.
- `DialogEdit::StyleColor` is reached only from that mailbox; the colour picker calls `edit_inspector_property` directly.
- Wheel reset (Home/Delete) and curve point nudging have no button.

## Changes that bypass Op
- Whole-project snapshots with undo: canvas fps (`main.rs:2664`), relinking (`relink.rs:192`, `:248`, `:285`), graphic asset binding (`workflow.rs:1134`), finished transcription (`caption_jobs.rs:524`).
- Save, take theirs and keep yours merge and write `project.json` (`main.rs:2188`, `:2137`).
- `prepare_project_edit` (`main.rs:382`) applies the Op, then removes unused generated layout clips; `plastic edit` does not.
- Files: `.plastic/export-preset.json`, `.plastic/stabilize/`, exported media, `.srt` and PNG frames.

## CLI and MCP routes
- `plastic edit --ops -` accepts every Op, although its help text names only five. `plastic set` is one `patch`.
- Both edit the saved project. They do not see unsaved window edits, and undo becomes a revision, not a step in the window's 100-step history.
- No MCP tool takes raw Ops: use `apply_timeline` (TSX), `set_effects`, `audio_effects`, `retime_media`, `stabilize_media`.

## Logic to lift out of the window
- `Preview::base_property_edit` (batching rules), `caption_words`, `apply_caption_style_to_all`, `start_export`, `cycle_canvas_fps`. Most other edit builders are already pure functions.

## Data the phone needs
- Fonts: the Mac's `cx.text_system().all_font_names()` plus Inter; no CLI lists installed fonts. Caption fonts ship in `assets/fonts/captions`.
- Shader presets with parameter ranges: `plastic_core::shader_presets::catalog()` (50, from `assets/shaders/catalog.json`).
- Built-in effects and defaults: `shader_ui.rs:14`, `:21`, `:100`. Pro effect defaults: `fx_inspector.rs:154`. Speed ramps: `fx_sound.rs:69`. EQ types: `fx_sound.rs:143`.
- Transitions: `panels.rs:570` (groups), `plastic-core/src/motion.rs:272` (lengths). Blend modes: `model.rs:806`. Layouts: `layout.rs:38`. Caption presets: `plastic_render::caption::preset_ids()`. Swatches: `u6d_picker.rs:47`. LUT presets: `color.rs:361`, not offered in this panel. Export tables: `panels.rs:295`, `u7b_export_dialog.rs:210`.
- Live state: playhead, selection, animated values, the draft picture while dragging, scope bins, analysis, transcription and export progress, notices.

## Drawn in the Inspector or export dialog but owned by other files
- Not inventoried here: title animation (`motion_inspector.rs`), motion presets (`motion_presets.rs`), caption preset buttons (`gui2_caption_presets.rs`), Words, Keyframes and graphic Source tabs (`workflow.rs`), export presets, destination tabs, range, GIF and watermark controls (`pro_export.rs`, `u7b_*`, `video_export_range.rs`, `u7c_gif.rs`, `u7d_watermark.rs`).
- `fx_sound.rs` (speed and audio effects) is included here because it is drawn on the Clip tab; expect overlap with an audio slice.

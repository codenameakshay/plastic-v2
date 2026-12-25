# Audit 2: inspector-motion

Read from the code. Nothing ran on a Mac or an iPhone. One row per item in `inspector-motion.tsv`.
Short paths: `mac/` is `crates/plastic-preview/src/`; `UI/` and `Model/` are under `ios/PlasticRemote/`. IDs are without `inspector-motion.`.

## Bugs

1. **A title's shadow cannot be moved, and a tap throws its offset away.**
   With one title selected, Shadow X and Shadow Y have a range of ±3.4e38 (`mac/inspector_control.rs:332`). The phone rounds with `min + round((value - min) / grid) * grid` (`UI/Inspector/InspectorMath.swift:43`, called at `UI/Inspector/InspectorControls.swift:37`). At that size the value disappears.
   Trigger: select one title, Adjust, Shadow X, type 5 or press +. It saves 0. The same sum outside the app gives 0 for 5, 1, -3 and 12.5.
   Fix: in `snap`, round `value / grid` when `min` is not a small number, or leave out `min` when `abs(min) > 1e9`. The Mac rounds again anyway. Add this range to `InspectorTests`.
2. **A graphic behind a person is drawn in front of them on the phone.**
   Only the window's render loop starts the job that cuts the person out (`mac/main.rs:930`). The renderer for the phone submits the project without it (`mac/remote/player.rs:309`).
   Trigger: close the project's window, then open a project on the phone with a behind-subject graphic that has no cutout yet. Captions put behind a person on the phone use another way and are not affected.
   Fix: start `code_mattes::Job` from the phone's session after a frame is drawn, and show it as a job.
3. **Text boxes for code change what is typed.**
   The template box (`UI/Inspector/InspectorCustomViews.swift:1124`) turns off neither autocorrection nor capitals. It and the source box (`:1039`) also leave smart punctuation on. Apple documents that its default depends on the keyboard type, and neither box sets one. Lists are read as JSON (`tools/code-render/motion/templates/catalog.rs:64`), so a curly quote is refused.
   Trigger: edit `series` of a bar race and type a new `{"label": "A", ...}`. Needs a look on a device.
   Fix: `.keyboardType(.asciiCapable)` is not enough for text in other languages. Use a small `UITextView` wrapper with smart quotes, smart dashes, capitals and correction off, for both boxes. Plain text fields of a template can stay as they are.
4. **After the speech model downloads, nothing happens if the panel was closed.**
   The phone, not the Mac, starts the transcription (`UI/Captions/CaptionsModel.swift:518`), and only the open Captions panel listens (`UI/Panels/CaptionsPanel.swift:98`). The Mac window goes on by itself (`mac/caption_jobs.rs:546`). A failure is lost in the same way: `reload` picks up running jobs only.
   Trigger: Download model (574 MB), close Captions, wait.
   Fix: a `then_transcribe` option on `captions.download_model`, so the job itself goes on. In `reload`, also take the newest failed captions job.
5. **Captions cannot be made from words that were already heard when the speech model is missing.**
   `mac/remote/captions.rs:811` refuses before it looks at the saved words (`:871`). The window uses them first (`mac/d1b_caption_source.rs`).
   Trigger: open a transcribed project on a Mac without the model, Transcribe with Auto-detect.
   Fix: refuse only when `media_id` is set, `listen` is true or `has_source_words` is false.
6. **New behind-subject presets do not go behind the subject. This is wrong on the Mac too.**
   `subject_preset` (`mac/gui2_caption_presets.rs:8`) knows only the older IDs. `landmark-v2` and the other `-v2` styles come first in the list. The command line removes `-v2` before it compares (`crates/plastic-cli/src/main.rs:2346`).
   Trigger: choose Landmark v2 for a caption over a person. The text stays in front, and the phone's card has no person mark.
   Fix: remove the `-v2` suffix in `subject_preset`. One line, used by both apps.
7. **Paste beside a property pastes another one.**
   Each keyframe row has its own Paste (`UI/Inspector/InspectorCustomViews.swift:757`, `:776`), but the keys always go to the property they were copied from.
   Trigger: copy Scale keys, then tap Paste beside Opacity. Scale gets the keys.
   Fix: one button above the rows that names the property, such as "Paste scale keys". The Mac must send that name with `has_clipboard`.
8. **+ Keyframe at playhead is refused outside the clip.**
   `mac/remote/inspector.rs:2747` has its own copy of the rule. The window puts the keys on the nearest edge (`mac/panels.rs:935`), and so does Add keyframe in the phone's clip menu.
   Fix: call `panels::keyframes` in `key_add_four`.
9. **Style & Colours opens the wrong tab.** `UI/Captions/CaptionWordsView.swift:109` opens Adjust on Clip; the colours are on General.
   Fix: set `editor.timeline.adjustTab = "caption_general"` before `page = .adjust`.
10. **Bold, Italic, Underline and Strikethrough ignore the value that the phone sends.** `mac/remote/inspector.rs:2275` flips what the project has now.
    Trigger: another writer makes the title bold just before you switch Bold on. It goes off.
    Fix: do nothing when the present state already equals the value.

## Gaps

Most valuable first.

1. **Title shadow.** Partial: `title-shadow`. Bug 1 closes it.
2. **Motion graphics.** Partial: `template-edit-apply`, `graphic-edit-source`, and ten `template-params-*` rows (code walkthrough, code diff, function plot, bar race and equation derivation, old and v2). Bug 3 closes them.
   The other eleven templates work. All colours are typed as hex, as on the Mac. A colour row, a number row and a list editor would be faster on a phone.
3. **Speech to captions.** Partial: `whisper-download`, `transcribe-error`, `transcribe`. Bugs 4 and 5 close them.
4. **Behind-subject graphics.** Missing: `matte-prepare`. Bug 2 closes it.
5. **Keyframes.** Partial: `key-curve`, `keyframe-add-four`, `+lane-name`, `+lane-key-readout`.
   Work: tick the present curve in the key sheet (the phone has it in `KeyTarget.ease`); bug 8; draw the clip's name on a lane; show time and value in the timeline's keyframe sheet, with a field that sends `key_set`.
6. **Live picture.** Partial: `shader-params`, `+multi-select-drag-preview`.
   Work: give shader colours an open edit like other controls and draft while the colour picker moves. For more than 24 clips, send the control and the value and let the Mac build the draft.

Small differences on second ways to the same control, so their rows stay `works`:
- Speed & freeze frame in the clip menu changes one clip (`UI/Timeline/TimelineSheets.swift`), also when several are selected. Adjust > Speed changes all, as on the Mac.
- The notes about volume and low-pass keys say to edit them in TSX (`mac/remote/inspector.rs`, `fx_volume_keys`). The phone has an editor for them in Audio > Volume over time, so the note should say that.
- The phone can also edit speed ramps, custom curves, volume keys and bound media, which the Mac window cannot.

`mac-only`: `timeline-tsx-live`, `live-snapshot`. `same-as`: the two system colour dialogs and the caption position key.

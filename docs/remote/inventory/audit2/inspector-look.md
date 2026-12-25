# inspector-look: phone against Mac

Read in the code only; nothing was built or run. `inspector.rs` means `crates/plastic-preview/src/remote/inspector.rs`; other Mac files are in `crates/plastic-preview/src` unless a crate is named. Phone files are in `ios/PlasticRemote/UI`.

317 rows: 295 works, 14 partial, 2 missing, 4 mac-only, 2 same-as. 4 rows are new (`+`).
`partial` means that a person misses something or gets another result. A harmless difference stays `works`, with a note in the gap column.
The Mac describes every control of Adjust and the phone draws it, so ranges, steps, units and batching come from one place. Most faults are in the few parts that the phone computes or draws itself.

## Bugs

1. **Shadow X and Y of one title are always saved as 0.** `Inspector/InspectorMath.swift:43`, range from `inspector_control.rs:332`.
   Trigger: select one title, Adjust > Shadow, type 5 in Shadow X or tap +. An offset that was there is lost too.
   Cause: the range is ±3.4e38 and the phone rounds with `min + n * grid`. At that size a double has no digits left, so 1, 5, -20 and 300 all give 0 (recomputed with doubles).
   Fix: when `max - min` is very large, round with `(value / grid).rounded() * grid`, then clamp. Add this case to `ios/Tests/InspectorTests.swift`, which has none for it.
2. **Code typed on the phone gets curly quotes and long dashes.** `Inspector/InspectorCustomViews.swift:1038` (shader and graphic source) and `:1124` (template values).
   Trigger: with the iOS default Smart Punctuation, type `"a"` or `i--` in Source, then Apply: it does not compile. `autocorrectionDisabled()` does not turn this off.
   Fix: a small `UITextView` wrapper with `smartQuotesType`, `smartDashesType` and `smartInsertDeleteType` set to `.no`.
3. **RGB and HSL make a see-through colour opaque.** `inspector.rs:2971`, and `inspector.rs:2152` for shader colours.
   Trigger: a caption background of `#00000080`, open the picker, choose RGB, Apply. The window keeps the alpha that the colour had (`u6d_picker.rs:17`); the service always parses with 255.
   Fix: the sheet sends the alpha of the colour that it shows, and the service parses with that.
4. **Both sides: with the Perspective model the stabilization status is about the wrong analysis.** `inspector.rs:752` and `:778`, `bf22_stabilize.rs:422`, `crates/plastic-media/src/stabilize.rs:208`.
   Trigger: analyse a clip, then choose Perspective. The panel still says "Analysed" while the picture fails. After a Perspective-only analysis from the phone it says "Not analysed".
   On the Mac, Refresh cannot repair it, because it always runs Similarity (`bf22_stabilize.rs:282`). On the phone, Refresh uses the chosen model.
   Fix: give `status` the model (`cache_file_for` exists already), use `load_model` for the report, and pass the clip's model at `bf22_stabilize.rs:282`.
5. **Mac: Face blur breaks the picture of a clip whose faces were never found.** `fx_inspector.rs:410`, error from `crates/plastic-media/src/tracking.rs:253`.
   Trigger: Face blur on, in the window. The renderer wants a face track and names a terminal command; the window has no button for it. The phone finds the faces first (`remote/subject.rs`, `faces`).
   Fix: start the same job from the window's button.
6. **Both sides: a second film effect hides the first.** `crates/plastic-core/src/plan.rs:271`, `shader_ui.rs` `insert_effect`.
   Trigger: Add Grain, select the clip again, Add Vignette. Each adds a layer over the clip, and only the top effect layer is drawn, so the grain is gone without a word.
   Fix: draw every effect layer. Until then, a note under the Effects buttons.
7. **Bold, Italic, Underline and Strikethrough ignore the value that the phone sends.** `inspector.rs:2276`.
   Trigger: the title is bold already, from the Mac window or from a tap still on its way, when the phone sends "on". The Mac turns bold off.
   Fix: change nothing when the present state already is the wanted one.
8. **Switches and choices do not show the tap until the Mac has answered.** `Inspector/InspectorControls.swift:171` and `:188`.
   Trigger: any switch on a slow network. Its value comes only from the Mac, so it should fall back until the answer comes (seen in the code, not on a phone), which invites a second tap. Numbers, wheels and curves keep the new value (`localValue`).
   Fix: the same local value for these two rows.
9. **"Sample from preview" can start behind the panel.** `Inspector/InspectorControls.swift:476`, `EditorView.swift:135`.
   Trigger: pull Adjust to full height, open a colour, tap Sample from preview. The panel stays at full height over the picture that must be tapped.
   Fix: bind the detent and set it to medium while `eyedropperActive` is true.
10. **Project history shows internal names.** `inspector.rs:2012` saves the control's ID as the label.
    Trigger: change Exposure on the phone, open Project History: the entry is `colour_0`. Others read `fx_key_mode` or `wheel:lift`. Edits from the viewer say "Crop (iPhone)".
    Fix: send the control's own label along and save that.
11. **The value is too coarse while a fine slider moves.** `Inspector/InspectorControls.swift:31` uses two decimals.
    Trigger: a shader with steps of 0.001, such as the RGB shift of Glitch: 0.004 reads 0.00 until release.
    Fix: take the number of decimals from `step`, as `shader_ui.rs:272` does.
12. **Tapping a caption in the transcript does not pause.** `Captions/TranscriptView.swift:261`. The Mac pauses first (`f1_seek.rs:20`). Fix: call `pause()` before `seek`.
13. **Some buttons stay on in a read-only project.** `inspector.rs:626` (Hidden) and `inspector.rs:1287` (Paste and Reset grade) look only at locked tracks, not at `read_only`. The tap then fails. Fix: pass the read-only state to both.

To check on a phone: wheels, curves and the shader pad take every touch from the first point (`Inspector/InspectorCustomViews.swift:80`, `:250`, `:991`) inside a scrolling page. A swipe that starts on the curve plot may add a point, and one on a wheel may move it.

Inventory mistake: `caption-preset-scope` starts at All captions on the Mac too (`main.rs:4986`), not at This caption.

## Gaps

Most valuable first.

**1. Numbers that cannot be set**
- `title-shadow-x`, `title-shadow-y` (partial): bug 1. A title's shadow cannot be placed on the phone at all, unless several titles are selected.

**2. Scopes that can be read**
- `scopes-plot` (partial): the plot has no guides. Waveform and Parade lack the lines at 0, 25, 50 and 75%, Histogram its three lines, and Vector the centre cross and the R Mg B Cy G Yl targets. Without them a person can see a change but not a level or a hue.
  Work: draw the lines of `scope_guides` (`inspector_control.rs:122`) over the picture in `Canvas/ScopesView.swift`, or in the service's PNG (`remote/viewer.rs:750`).

**3. Files and folders on the Mac**
One Mac file and folder picker for all of these. `Media/MacFilesSheet.swift` already has the browser and the permission.
- `export-folder`, `export-path` (partial): only In the project, Beside the project and Movies. No other folder and no external drive.
- `lut-import` (partial): only from the iPhone's Files. LUTs mostly lie on the Mac, and the browser does not list `.cube`.
- `export-relink`, `transcript-relink` (partial): the Mac's search goes by the old file name. A renamed file cannot be pointed at; it must be uploaded as a new copy.
- `export-folder-details` (partial): the full path is never shown.

**4. Colour entry**
- `picker-type` (partial): bug 3.
- `picker-swatches` (partial): on a see-through colour the phone keeps the opacity and the Mac does not. Choose one rule for both.

**5. Writing code**
- `shader-code-type` (partial): bug 2. There is also no Tab key and no Undo button. The graphic source has the same editor.

**6. Fine work with a finger**
- `numeric-drag-cancel` (missing): a slider, wheel, curve point or shader point cannot be let go without saving. Undo is the only way back.
  Work: a Cancel while dragging that drops the draft, or a drag far away from the control.
- `curve-point-keys` (partial): no small step and no typed position for a curve point, and no VoiceOver action to move one. The wheels have such actions.
  Work: four arrows of 0.01 for the selected point.

**7. Words after an action**
- `+stabilize-apply-note` (missing): "Apply to all N clips" says nothing afterwards. The Mac says how many clips changed.
- `+caption-style-all-match` (partial): in Adjust > General, "Apply style to all captions" does nothing and says nothing when all match. The Captions panel does say so.

**8. Shorter ways (rows that work)**
- Adjust > Colour has no way to the looks; they are in Effects > Looks (`colour-browse-looks`).
- Adjust on a caption has no way to its presets and words; they are in Captions > Style & Words (`tab-caption-presets`, `tab-caption-words`). The other direction has a button.
- A copied grade stays on its side: copied on the phone, it cannot be pasted in the Mac window, or the reverse (`grade-copy`).

**Not for the phone**
`export-reveal` (Finder), `export-keys` and `wheel-keys` (keyboard), `export-legacy-cycles` (hidden test layout). The phone has another control for the same result in each case.

# Media: second audit

Read from the code only. Nothing was built or run, so layout and timing findings say so. The rows are in `media.tsv`.

`inventory/audit/media.*` was not in the working copy, and nothing here is based on it.

Short names: `remote/` is `crates/plastic-preview/src/remote/`. Swift files are under `ios/PlasticRemote/`.

## Bugs

1. **"Generate image" can be offered and then always fail.** `remote/jobs.rs:129` runs `plastic` without setting `PATH`. The Mac window sets it (`u4_generation.rs:116`). At login the service gets the short system `PATH` plus the Homebrew folders (`plastic-media/src/process.rs:18`). `remote/media.rs:87` looks for `codex` with the longer `chat::tool_path()`, which also has `~/.local/bin` and `~/.cargo/bin`.
   - Trigger: install `codex` in `~/.local/bin`, start the service at login, generate an image from the phone.
   - Fix: add `.env("PATH", chat::tool_path()?)` to the command in `Handle::command`. It covers every job.
2. **A job that ends while the phone is offline never ends on screen.** `UI/Recipes/RecipeDetailView.swift:187` and `UI/Projects/StorageSheet.swift:88` listen for job events, but do not ask for the list again after a reconnect. The editor does (`UI/EditorView.swift:147`).
   - Trigger: move the library, or start a remix, and lock the phone until it is done. "Starting…" or "Copying…" stays, and the new project does not open.
   - Fix: pass `online: { Task { await jobs.load() } }` to `link.listen` in both. `UI/Settings/SettingsSubsheets.swift:99`, `:316`, `:446` and `UI/Settings/SettingsView.swift:361` have the same call.
3. **Insert, Overwrite and Append seem dead when the Mac refuses.** The refusal becomes `editor.notice`. Only the editor and its panel show that (`UI/EditorView.swift:131`, `:142`), and the source player lies on top of both (`UI/Canvas/SourcePlayerSheet.swift:582`).
   - Trigger: lock the first video track, open a source, tap Insert.
   - Fix: use `editor.perform` in `edit(_:)` and show the error text in the sheet, as `MediaDetailSheet` does.
4. **One unreadable file hides every missing file.** `missing_media` fails as a whole when a file exists but may not be opened (`w2_project_recovery.rs:154`). `remote/media.rs:168` turns that into "nothing is missing". The missing bar, Find and Send a copy go away, and the details say "Ready".
   - Trigger: one source in a folder that macOS does not let Plastic read, and another source deleted.
   - Fix: use `relink::missing_library_media` in `media_list`; it cannot fail. The error text also holds the full path on the Mac, which the phone should not get (`remote/media.rs:925`).
5. **Two "Generate image" screens with different rules.** Chat uses `chat.generate_image` (`remote/chat_service.rs:1434`), Media uses `media.generate_image` (`remote/media.rs:1250`).
   - The Media one does not refuse while the Mac window has unsaved edits. The Mac refuses (`u4_generation.rs:232`).
   - The lock for one image at a time is only in the Media one, so one from each can run together.
   - A job from Chat has another kind and is not listed in Media.
   - Fix: keep one method with both checks, and open the same sheet from both places.
6. **Leaving a recipe while it starts loses the result.** The Mac ignores Back until the remix has started. On the phone `onDisappear` stops listening (`UI/Recipes/RecipeDetailView.swift:188`). The project is made, but does not open, and the chat draft and chosen starter media are gone.
   - Fix: `.navigationBarBackButtonHidden(startJob?.isRunning == true)`, and `.interactiveDismissDisabled` with the same condition.
7. **Six slow questions can cut the connection.** Everything except edits shares six places (`remote/control.rs:73`), also `ping`. The phone closes the socket when a ping gets no answer in 4 s (`Link/MacLink.swift:172`).
   - Likely with link look-ups of up to 45 s. Cancel in `UI/Media/MediaLinkSheet.swift:54` only forgets the answer; the Mac goes on. Media search adds one request for each keystroke (`UI/Panels/MediaPanel.swift:126`), and each reads the saved insights of every file.
   - Fix: answer `ping` before the semaphore. Make the link look-up a job, so Cancel ends it. Wait 200 ms before a search, as `InsightsSearchSheet` does.
8. **Expand in the source player does not make 16:9 footage bigger.** The frame grows from 210 to 340 points (`UI/Canvas/SourcePlayerSheet.swift:413`), but in portrait the width is the limit. The column does not scroll. By its sizes it needs about 500 points, so in landscape and at half height the Mark and Insert rows do not fit. Not seen on a device.
   - Fix: put the column in a `ScrollView`, and let Expand open a full-screen cover.
9. **Cancel does nothing for insights and clip downloads.** The jobs show a Cancel button. Speech recognition has no cancel (`remote/media/insights.rs:126`), and the clip encoder gets a fresh one (`w2_media_save.rs:63`). A cancelled long analysis also blocks the next one with "Another clip is being analyzed."
   - Fix: give `MediaSave::write` and `whisper::transcribe` a cancel argument and pass `handle.cancel`. Until then, hide the button for these two.
10. **Several files chosen on the start card land in any order.** `UI/Canvas/ImportButtons.swift:42` queues files without a batch, so the clip whose upload ends first comes first, and each file is its own undo step. Photos on the same card do have a batch.
    - Fix: pass `batch: urls.count > 1 ? Uploads.newBatch() : nil`, as `MediaPanel.upload` does.
11. **Source In and Out survive a relink.** The Mac drops them when the file entry changes (`main.rs:2148`). The phone keeps them by media ID (`UI/Canvas/ViewerModel.swift:206`).
    - Fix: clear a mark when `doc.media[id]` changes.
12. **Ticks stay on files that are gone.** Tick a file, delete it on the Mac, then delete the rest from the phone: the Mac answers "unknown media" and refuses all of them (`remote/media.rs:902`). The Mac window skips such files.
    - Fix: keep only the ticks that are in `editor.doc.media` before asking.

Outside this area: a project's picture in the project list never changes once it is on the phone. `Model/ArtStore.swift:32` returns the saved copy and does not ask again.

## Gaps

No inventory row is `missing`. The order below is by value to a person who edits on a phone.

**1. Source player** (`source-expand`, `source-append`, `source-insert`, `source-overwrite`, `+source-marks-reset`)
Bugs 3, 8 and 11. This is the main way to pick a part of a clip on a phone.

**2. Making and following images** (`image-generate`, `image-open`, `image-jobs`)
Bugs 1 and 5. A finished image also leaves no row, and "Done" shows only while the Media panel is open. Say it from the editor, and list the last results as the Mac does.

**3. Finding a file that was renamed** (`relink-file`)
The search compares names only. `edit.media.relink` already takes any file that the Mac listed. Add "Choose on your Mac" for one missing file, with the browser of `MacFilesSheet`.

**4. Going on to the next step** (`layout-apply`, `effect-grade-layer`, `effects-open-shaders`)
The Mac opens the controls of what was just added; the phone stays in the catalogue.
- After a layout, open Canvas at its slots.
- After a grade layer, call `store.open(.inspector, tab: "colour")`, which exists.
- Add a link to the shader controls in Effects, and one from Colour to the color looks.

**5. Recipes** (`recipe-back`, `recipe-start-status`, `recipe-starter-media`)
Bugs 2 and 6. Starter media can only come from the phone. Offer the files on the Mac too; the file browser now needs an open project.

**6. Library storage** (`storage-location`, `storage-move`)
Bug 2. Only Movies and the top of other drives can be chosen. A library in its default place on a Mac without another drive cannot be moved at all. Let the user choose a folder with the Mac folder browser.

**7. Link look-up** (`reference-cancel`)
Bug 7.

**8. Small differences in the library**
- `card-status`: no "Preview failed", only a spinner and then an icon. Bug 4.
- `insights-results`: a shot without labels is an empty row. Write "No confident labels".
- `download-asset`: code graphics cannot be saved to the phone. Remove `!entry.isCode` in `UI/Media/MediaDetailSheet.swift:88`.

**9. Options of the command line that the phone leaves out**
- `+voice-generate`: track and ElevenLabs model.
- `+capture-page`: part of a page, size, scale, waiting time, two more themes.
- `+split-scenes`: sensitivity.

## Differences that look intended

- Import adds to the library by default; a switch places files too. The Mac's "Add" button always places.
- Files chosen together follow each other and are one undo step. On the Mac they lie on top of each other, with one step each.
- A transition can go to a cut chosen from a list, instead of a drag.
- A recipe preview starts by itself without sound.
- Looking through folders on the Mac needs a permission that is given at the Mac.

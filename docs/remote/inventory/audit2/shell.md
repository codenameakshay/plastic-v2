# Shell audit

Read from the code only. Nothing was built or run, so each "how to trigger" is what the code says will happen.
Paths: `ios/` is `ios/PlasticRemote`, `src/` is `crates/plastic-preview/src`.

| works | partial | missing | mac-only | same-as |
|---|---|---|---|---|
| 196 | 22 | 0 | 45 | 2 |

253 inventory rows and 12 new ones, marked `+` (the iPhone section of the Mac settings, and the export result in the title bar).
Every request that the phone sends has a handler with the same name on the Mac, and the parameters of the shell requests match.

## Bugs

1. **Mac: Use saved project drops all unsaved work without a question.** `src/main.rs:2163`, `src/main.rs:2185`.
   - Trigger: edit in the window, do not save, press Cmd+R (or Commands › Use saved project) when nothing changed on disk. `take_theirs` finds no other version and calls `reload`, which replaces the project and clears undo and redo.
   - Fix: without a conflict, do nothing and say so, as `mailbox_take_theirs` (`src/main.rs:3443`) already does for the phone. When the merge is blocked, ask first.
2. **Moving the library from inside a project leaves that project dead on the phone.** `src/remote/library.rs:307`, `ios/UI/EditorView.swift:115`.
   - Trigger: open a project, More › Settings › Storage and move library, move it. A project ID comes from its folder, so the open editor now has an ID that nobody knows. The picture still comes from the old copy, and each edit is refused with "That project is no longer on this Mac." and dropped.
   - Fix: offer the move only from the project list, or close the editor when a `library_move` job is done.
3. **A chat that works during a library move goes on in the old copy.** `src/remote/library.rs:314`.
   - Trigger: start a long chat turn from the phone, then move the library. The check asks `jobs.busy()`, and chat turns are not jobs. A write during the copy makes the move fail. A write after it lands in the old folder, where nobody looks.
   - Fix: refuse the move while any chat in `remote.chat.projects` is busy or runs in the background.
4. **Cut can empty its own clipboard after a lost connection.** `src/remote/timeline_tools.rs:719`.
   - Trigger: cut clips and lose the network before the answer. The phone asks again. `cut` fills the clipboard before `session.change` can see that this edit is already done. The clips are gone by then: the user gets "None of the selected clips exist anymore.", or, if a locked clip was in the selection, a clipboard with only that one.
   - Fix: fill the clipboard inside the edit closure, which does not run for a repeated `op`.
5. **The end of a sound job is never told.** `ios/UI/Timeline/TimelineStore.swift:365`.
   - Trigger: Remove silences from Commands or from the clip sheet on a clip without silences, or with a missing file. The phone says "Looking for silences…" and then nothing. Clean voice, Remove background music and Split vocals in the clip's Audio sheet use the same function.
   - Fix: remember the job ID in `startJob` and show a notice when it ends: the count, "No silences found.", or the error.
6. **A project's picture on the phone never changes.** `ios/Model/ArtStore.swift:28`.
   - Trigger: see a project in the list, change its first clip on the Mac, open the list again. `loadDiskImage` returns the saved picture and no request follows. A new project that gets the folder name of a deleted one shows the deleted one's picture.
   - Fix: add the `modified` time of the project to the cache key, as `mediaPoster` does with `version`.
7. **"Files are missing" stays after the files are back.** `ios/UI/Settings/ProjectToolsSheets.swift:21`.
   - Trigger: open a project with a missing file and relink it in Media. The banner stays until the project is opened again. A file that goes missing later is not told.
   - Fix: run `look()` also when `editor.doc.revision` or `editor.timeline.missingMedia` changes.
8. **A project saved by a newer Plastic still looks editable when no Mac window is open.** `src/remote/session.rs:128`, `ios/UI/Settings/ProjectToolsSheets.swift:36`.
   - Trigger: open a project on the phone, then save it with a newer version. The phone shows one message for 10 seconds. After that each edit appears, is refused and goes away. The read-only banner follows only the window's state.
   - Fix: keep the reading error in the session, send it as `read_only` with the reason, and show the same banner.
9. **Shuttle leaves the wrong speed.** `ios/UI/Canvas/ViewerModel.swift:565`, `ios/UI/Canvas/ViewerModel.swift:580`; Mac rule in `src/pro_transport.rs` (`jog`).
   - Trigger: choose 1.5×, then Stop jogging, or Shuttle reverse from pause. The Mac goes back to 1×. The phone does so only when Shuttle forward had set the speed.
   - Fix: set the rate to 1 in `jogReverse` when reverse starts, and in the Stop jogging command.
10. **Reset first-run setup shows nothing on the phone.** `ios/UI/LibraryView.swift:232`.
    - Trigger: Settings › Reset first-run setup, Done. The welcome comes back only after the list loads for another reason.
    - Fix: load the list when the Settings sheet closes.

Inventory error: `shell.cmd-loop` says that Loop without marks repeats everything. The Mac code loops only between marks (`src/main.rs:521`), and the phone does the same.

## Gaps

No row is `missing`. The 22 `partial` rows, by the work that closes them, most useful first:

1. **Open a portable copy or a project from outside the library** (`project-open`). The phone can make a `.plasticproj` and cannot open one. Needs:
   - an upload that takes this file type, and a request that runs `plastic project open` on it;
   - a document type in `ios/project.yml`, so that Files and Mail offer Plastic;
   - the same for a project folder, through the Mac file list when the user allows that.
2. **Choose any file when relinking** (`relink-library-file`, `relink-export-file`). The search is by name, so a renamed file on the Mac cannot be chosen. `edit.media.relink` already takes any file from the Mac list; only a picker is missing in `FindMissingSheet`. Reuse `MacFolder`.
3. **Tell how work ended, and keep messages readable** (`cmd-remove-silences`, `status-notice`, `status-details`, `dashboard-notice-details`, `open-failure`, `agent-tools-status`, `agent-tools-error-details`).
   - An error should stay until it is dismissed, as on the Mac, or be kept in a short list of recent messages.
   - Long text should scroll. Now it is cut at 14 lines, and at 3 lines when a project does not open.
   - The project list and Settings need the same message with details, not a line that goes away after 4 seconds.
   - Reading the agent tool destinations needs a busy state.
4. **Keep what the phone shows up to date** (`missing-prompt`, `readonly-banner`, `dashboard-thumbnail`, `onboarding-reset`). Bugs 6, 7, 8 and 10.
5. **Safe retry of Cut** (`cmd-cut`). Bug 4.
6. **Commands that search does not find** (`palette-results`): New project, Open project, the Edit, Audio and Deliver workspaces, Append, Insert and Overwrite, Save local changes over conflicts, Use saved project. Add them, or add their names as search words to the commands that do the same.
7. **Leave the Colour workspace** (`cmd-workspace-edit`). An "Edit workspace" command that turns off the scopes that Colour turned on.
8. **Shuttle speed** (`cmd-jog-stop`, `cmd-jog-reverse`). Bug 9.
9. **Any folder for the library** (`library-location-move`). Now only Movies and the top of each drive. Bugs 2 and 3 come first.
10. **Small texts** (`agent-codex-status`, `agent-tools-review-details`). Say that custom providers can still work, and show the path of the installer.

## Mac-only

45 rows: window management, the macOS application menu, Finder, keyboard movement and key bindings, the size of the Mac interface, sleeping windows, the log file, `timeline.tsx` from a code editor, and turning on, pairing and folder access for the iPhone service. The last three are at the Mac on purpose: a phone must not let itself in.

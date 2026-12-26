# Audit 2: chat and export

Read from the code on Linux; nothing was run on a Mac or an iPhone. Phone paths are under `ios/PlasticRemote`,
Mac paths under `crates/plastic-preview/src`. The table is `chat-export.tsv`. Ids with `+` are new.

Every `chat.*` and `export.*` request that the phone sends has a handler, and the parameter names match on both sides.

## Bugs

1. **Mac: closing the window during an export ends the export without a question.**
   `main.rs:1717` (`prepare_close`) asks only about `background_export`, not `export`. The window goes, and `Drop`
   (`main.rs:1523`) cancels the job. Trigger: Export, Continue in background, close the window of a saved project.
   Fix: test `self.is_exporting()` there and show the same note.
2. **iPhone photos reach the agent as HEIC, which it cannot read.**
   `UI/Panels/ChatPanel.swift:134` asks Photos for `.current`. The image form already asks for `.compatible` for this
   reason (`UI/Chat/ChatSheets.swift:519-520`). The Mac passes the path on unchanged (`chat/process.rs:110`).
   Trigger: attach a normal camera photo and ask about it. Fix: `.compatible` for pictures, or convert HEIC to JPEG
   in `upload_attachment` (`remote/chat_service.rs:1552`), which also covers "Choose file". Keep `.current` for video.
3. **The export page for missing media can become a dead end.**
   `UI/Export/ExportProgressView.swift:137` filters the Mac's fresh list by `timeline.missingMedia`, which is read again
   only when the project changes (`UI/TimelineView.swift:34-41`). Trigger: eject the drive while the editor is open,
   then export. The page says "Ready to retry", offers no way to relink, and Retry comes back to the same page.
   Fix: call `loadReadouts` when the page appears, and treat every listed file as missing until that answer.
4. **Generate image fails when the agent program is not in the Homebrew or system folders.**
   The window sets `PATH` from `tool_path()` (`u4_generation.rs:116`). The service does not (`remote/jobs.rs:130`), and its
   login item starts with a bare `PATH`. Trigger: `codex` in `~/.local/bin` or `~/.cargo/bin`; chat works, the image job
   says that it cannot start the program. Fix: `.env("PATH", chat::tool_path()?)` in `Handle::command` and in
   `ask_plastic` (`remote/jobs.rs:183`). This also fixes image generation in Media.
5. **The ProRes 4444 preset, which only the phone offers, is half connected.** The Mac's codec table has no such codec, so
   `codec_index` is null and the phone keeps the old one (`Model/ExportModels.swift:317`).
   - Format MKV with codec Auto (index 4), then this preset: "Invalid codec for MOV." and nothing can be exported
     (`remote/export.rs:664`). Fix: use codec 0 when the preset has no index.
   - The size estimate uses 20 Mbps and AAC sound (`pro_export.rs:42`, `:51` know only ProRes 422), so it is far too small.
     Fix: a ProRes 4444 case in both functions.
   - Advanced shows the old codec and a Quality list. The project remembers that codec, so after the editor is opened
     again the same choices make a different file. Fix: hide both lists while the preset is on, and save the preset ID.
6. **Source size ignores the chosen aspect but leaves it lit.** `UI/Export/ExportFormSections.swift:148-157`. Trigger: tap
   9:16, then Source. The file has the project's shape (`panels.rs:485-488`). The Mac has no Source button in this row.
   Fix: set `aspectIndex = 0` when size 0 is chosen.
7. **"Could not start chat." hides the reason.** `launch` puts the reason in the transcript (`chat.rs:654`), but the service
   leaves before it marks the chat as changed (`remote/chat_service.rs:1145-1146`), and the phone does not ask again
   (`Model/ChatStore.swift:264`). Trigger: any failure to start that is not a setup problem. Fix: mark it changed first
   and return the text of that row.
8. **Opening Chat offline says "No enabled local agent".** `UI/Panels/ChatPanel.swift:217` tests for no agents before it
   knows any. The card then sends the user to the Mac's agent settings for nothing. Fix: require `store.loaded`, else
   show the offline text.
9. **Two quick taps can undo each other.** Requests without `edit.` run side by side (`remote/control.rs:88-97`).
   - Skills: the second tap sends the set from before the first answer (`Model/ChatStore.swift:460`), so the first skill
     goes off again. Fix: change `enabledSkills` at once and put it back on an error.
   - Export options: an older save can land last (`Model/ExportStore.swift:229`). Fix: chain the saves in one task.
10. **Retry export forgets Replace.** `UI/Export/ExportProgressView.swift:161` calls `startExport()`, which resets
    `replaces` (`Model/ExportStore.swift:285`). A second file `name-2` appears without a question; the Mac asks again.
    Fix: pass the last choice.
11. **Switching an agent on or off loses its sign-in state.** The answer has no sign-in state
    (`remote/chat_service.rs:1502`), and `Model/ChatStore.swift:550` takes it as it is, so "Signed in" and "Run … in
    Terminal" both turn into "Installed". Settings keeps the old value (`UI/Settings/SettingsView.swift:450`).
    Fix: do the same here.
12. **Chat settings can name a model that will not run.** `remote/chat_service.rs:634` sends the saved choice; the Mac shows
    the one after `turn_choice` (`chat.rs:1122`). Trigger: a saved model that the agent no longer lists. Fix: send
    `turn_choice` and fall back to `choice` while models load.
13. **Not proven, needs a phone:** `UI/LibraryView.swift:206` takes the starter prompt out of view state while the view is
    drawn. If the closure runs again before the editor appears, the prompt is gone. Fix: carry the prompt in the
    navigation value.
14. **Minor:** a reply that links one file twice gives two cards the same ID (`Model/ChatModel.swift:11`), so SwiftUI may
    drop one. Fix: identify the cards by position.

## Gaps

Most valuable first.

**Attach and look at files** (`chat.attach-pick`, `chat.file-thumbnail`, `chat.file-quicklook`, `chat.linked-files`)
- Fix HEIC (bug 2).
- Make draft chips open `ChatFilePreviewSheet`. Uploads already bring a token (`Model/ChatFiles.swift:85`) that nothing
  uses; project media needs one from the Mac.
- Add "From your Mac" to the Attach menu with the existing `MacFilesSheet`.
- Let `Reach` (`remote/chat_service.rs:385`) also accept files in the listed places when the Mac's setting for looking
  through folders is on. Today a file that the agent wrote elsewhere is only "Unavailable".

**Choose where an export goes** (`export.path-folder`, `export.recover-folder`, `export.path-edit`,
`export.path-readout`, `export.path-folder-details`)
- Only three folders are offered, and the first choice is a hidden folder inside the project; the Mac starts beside it.
- Add "Another folder…" with `MacFolderPicker`, which chat and media already use, and accept its ID in `folder()`
  (`remote/export.rs:466`). It needs the same Mac setting. Its button says "Search in …", so give it a label.
- Start with "Beside the project", so a person at the Mac finds the file.
- The full path stays private by design. The folder name is enough if any folder can be picked.

**Missing media at export** (`export.missing-list`, `export.missing-retry`)
- Bugs 3 and 10.

**Image generation from chat** (`chat.generate-image`)
- Bug 4.

**Agent state** (`chat.agent-missing`, `chat.agent-status`, `chat.skill-toggle`)
- Bugs 8, 9 and 11. Also say for the second agent that custom providers can work without a login, as the Mac does
  (`u5_dashboard.rs:154`).

**Presets** (`+export.preset-active`)
- Light the preset that the settings match, as `active_preset` does on the Mac (`panels.rs:449`).

**Works, but could serve a phone better**
- The Chat button in the editor shows no running turn and no waiting question (`UI/EditorView.swift:58`). The agent can
  wait for an answer that nobody sees. A badge like the one on Export would do.
- Export and chat end while the phone is locked: the notice is made by the app itself (`Model/ExportStore.swift:182`),
  so it does not come once iOS has suspended the app. That needs a push service.

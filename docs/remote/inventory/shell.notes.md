# Shell slice notes

Paths are under `crates/plastic-preview/src` unless given. "Support" is `~/Library/Application Support/plastic`.

## What the phone cannot do today
- The CLI and MCP edit `project.json` on disk. The window holds unsaved edits in memory and merges disk changes in. There is no autosave.
- Save, undo, redo, copy, paste, In/Out, loop and multi-select have no live route. The mailbox `.plastic/command.json` (app.rs:307) accepts only seek, play, pause, select, reload, sleep, wake, snapshot, close, export and chat in release builds. `editor_action` (editor_actions.rs) has save, undo and redo, but only in proof builds with capture-only set.
- `plastic undo` restores saved revisions in `.revs`. The window's undo is a separate in-memory stack of 100 whole-project snapshots. An outside edit is merged into those snapshots, so window undo does not remove it.
- `plastic app reload` drops unsaved edits and both undo stacks. Do not use it as a refresh. The window polls the file every 500 ms by itself.
- New, Open, Save As, Import and Move library use macOS file pickers; relink and Export Frame use a typed path. The phone needs a Mac file browser or upload for all of them.
- `app.json` has no conflict ids, startup prompt (recovery or missing media), audio error, or undo depth. The phone needs these.

## Surprising behaviour
- Two Settings screens: the Projects window (agents, tools, privacy, first run) and the editor overlay (shortcuts, library location). Two Storage screens: a size report, and the library move.
- Each project window is its own process, and one project can have only one editor. Window list: `Support/editor-windows/<pid>`, order in `menu-order.json`.
- "New Project Dashboard" (Cmd+T) opens the same overlay as "Show Dashboard" (Cmd+1). It does not make a new window.
- Cmd+2 is bound twice: it switches to window 2, or toggles the Inspector when there is no window 2.
- Edit menu items resend the default key. After a user rebinds Undo, Edit › Undo sends Cmd+Z, which no longer runs Undo on the timeline.
- Cmd+R keeps unrelated local edits when there is a normal conflict. With no conflict, or a blocked one, it reloads everything without asking.
- Projects window delete moves bundles to `<library>/.project-trash`, with no restore or empty button. `plastic project rm` uses the macOS Trash.
- A project card opens the bundle in place. File › Open runs `plastic project open`, which first copies a bundle from outside the library into it.
- Read-only starts only when a newer Plastic changes a project that is already open. The banner says Restart to update, but nothing in the window calls `plastic update` (crates/plastic-cli/src/update.rs).
- Window switching runs app_windows.rs, which starts `swift` on a script each time, so it needs the Swift tools on the Mac.
- With more than four awake windows, the oldest idle one sleeps. The window has no sleep button. A sleeping window still accepts commands; most of them wake it.
- Recovery and missing-media prompts block every command except close, so a remote client sees "Resolve the startup dialog first."
- Op times in JSON: an integer is flicks (705,600,000 per second); text such as "1.5s" is rounded to a millisecond. Send flicks for frame-exact edits.

## Changes that bypass Op
- `commit_snapshot` (main.rs:1867): relink, recovery draft, silence removal, track delete. Whole project swapped in as one undo step.
- `add_files_to_project` (main.rs:2331): `ops::add_media`, then AddTrack and Insert applied directly, without the graphic check in `edit`.
- `adopt_merge`, `reload`, undo and redo replace the whole project. `finish_missing_media` saves to disk at once.
- timeline.tsx watcher (workflow.rs:613) writes `project.json` when the file changes.
- Rename in the Projects window (u5_projects.rs:119) writes the name straight to disk; an open editor then merges it.
- Opening a project can write it: `AppFiles::open_snapshot` (app.rs:415) links old cutouts and saves a revision.

## Data the phone needs
- Projects: u5_projects.rs:440 `list`. Posters are made on demand at 224 × 126 (u5_dashboard.rs:213) and held in memory, not on disk.
- Library root: `PLASTIC_LIBRARY`, else `Support/library-root.json`, else `~/Movies/plastic`.
- Commands: x2_bindings.rs:60 `SHORTCUTS` (69) and project_menus.rs:347 `FIXED_SHORTCUTS` (8). Five key presets: x2_bindings.rs:142.
- Settings files in Support: `agents.json`, `onboarding.json`, `editor-zoom.json`, `preview-quality.json`, `keyboard-shortcuts.json`, `library-root.json`.
- Playback rates: crates/plastic-core/src/preview_rate.rs:17. Preview quality: preview_quality.rs:14.
- Seven starter prompts: chat/dashboard.rs:18. Six title styles: browser.rs:163.

## Left to other slices
- The `--edit-prompt` window (chat/dashboard.rs: starter prompts, draft box, Open project, Browse recipes) and u4_recipes.rs. This slice covers only the button that opens it.
- Root mouse move and mouse up in main.rs:4453 and 4490 route drags owned by the timeline, viewer, Inspector and source preview. Export sheet keys (main.rs:4382) belong to export.
- `cmd-*` rows cover each command as run from Commands or its key. Other slices may list the same command from its button.

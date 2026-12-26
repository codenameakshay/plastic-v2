# media slice: notes

Paths are under `crates/plastic-preview/src` unless given. Rows are in `media.tsv`.

## Edit paths that bypass `Op`
- Delete media, relink, replace clip and reference import build a whole `Project` and call `commit_snapshot` (`main.rs:1867`). Undo works, but no `Op` can be sent for them. The phone needs new commands for these.
- Import (`add_files_to_project`, `main.rs:2331`) edits `self.project` in place, then pushes history. Media entries have no `Op`; only the clip insert does.
- Filling a layout slot is an `Op::Batch`, but `prepare_project_edit` (`main.rs:382`) then prunes the old generated source track. `plastic edit` calls `ops::apply` directly and leaves that track behind.
- Image generation and recipe remixes run the `plastic` CLI, which writes to disk. The open editor then reloads the project.

## CLI and editor work on different state
- GUI edits stay in memory, unsaved, with an in-memory undo stack. CLI and MCP edits save to disk at once. This is why every Op row says `partial`.
- `app_command` (MCP) and `plastic app` can seek, play, select, export and chat. They cannot run an Op in the live window.
- Add title and similar mailbox actions exist only in proof builds (`app.rs:341`).

## Surprising behaviour
- "Add" places files on the timeline; Cmd-I only adds them to the library. The labels do not say so.
- Placing several files at once stacks them at the same playhead time on the same track, one undo step each. `Op::Insert` does not refuse overlaps.
- Import picks the first track of the kind even if it is locked. The insert then fails and the file is not imported either. Insert from a card skips locked tracks.
- The GUI never copies imported files. `plastic media add` copies files from temp folders, Downloads and the library. Phone uploads must land somewhere permanent, such as `<project>/media`.
- GUI relink keeps the old duration and size. `plastic media relink` refreshes them.
- "Locate file…" and "Locate folder…" are typed-path prompts, not file pickers.
- HEIC, HEIF, TIFF, BMP, AVI, WMV, FLV, MTS and M2TS are converted only by the GUI import (`w2_media_ingest.rs:14`). The CLI has no such step.
- Speech insights live in memory and are lost when the window closes. Visual insights are cached on disk. Only one clip is analysed at a time.
- The insights whisper run does not use the `plastic audio transcribe` path, so its result is not shared with the CLI.
- Thumbnails, waveforms and filmstrips stop decoding while the timeline plays.
- The source player closes when the timeline plays or another card is selected. It starts muted.
- I, O, E, W and D act on the source player when it is open. Besides the keys, only the command palette offers them.
- Media cards cannot be dragged to the timeline. Only transition tiles can.
- The Recipes window opens only from the Projects window, through "Edit prompts and recipes".
- The recipe length and aspect filters are hard-coded: only `match-cut-sfx-edit` counts as fixed (18.4 s, 4:3).
- There is no GUI for renaming media, sorting, folders, or cancelling an image job or a conversion.

## Hidden modes
- `--no-activate` (background proof) disables pickers, links and storage moves, and swaps the save dialog for a confirm dialog.
- `PLASTIC_LIBRARY` overrides the library folder and hides "Move to…". `PLASTIC_YT_DLP` overrides yt-dlp for link lookup.

## Data the phone will need
- Media list with file, use and transcript state: `plastic media ls`. Posters and peaks: `<project>/.plastic/media`.
- Shader presets, 50 in 4 groups, with ranges: `assets/shaders/catalog.json`, read by `plastic_core::shader_presets::catalog`.
- Built-in effects: `BUILT_INS` in `shader_ui.rs:14`, defaults in `insert_effect`. Color looks: `LOOKS` in `f4_presets.rs:17`.
- Transitions: `transition_groups` in `panels.rs:570`; default durations in `plastic_core::motion::default_duration`.
- Title presets: `TITLES` in `browser.rs:163`. Layouts: `Preset::OPTIONS` in `plastic-core/src/layout.rs:38`.
- Recipes: `recipes/catalog.json` (40). Preview looks: `recipes/preview-grades.json`. Card colours and file lists are hard-coded in `u4_recipes.rs`.
- Titles, looks, built-in effects and transition groups live in the gpui crate, so a server must move them to core or copy them.
- Preset previews need a Mac render: `Sample::rgba` in `f4_presets.rs:69` takes no gpui type.

## Overlap with other slices
- The source player, its I/O/E/W/D keys, "Download clip…" and "Replace…" are listed here because these files own or open them. Merge duplicates by `mac_source`.

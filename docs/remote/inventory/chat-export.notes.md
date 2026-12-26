# Chat and export: notes for the phone remote

Paths are under `crates/plastic-preview/src` unless a crate is named. "Mailbox" is `<project>/.plastic/command.json` in and `app.json` out (`app.rs`).

## Biggest gaps
- Neither area uses `Op`. Edits here are whole-`Project` changes: turn undo, relinking, and Canvas FPS.
- An export started in the window cannot be cancelled from outside. `plastic jobs cancel` and MCP `cancel_job` only stop CLI and MCP jobs.
- `app export` renders the live timeline but takes only a path. `plastic export` takes the options but renders the saved project. The phone needs one command with both.
- Chat has no outside route for history, rename, delete, new, close, queue, steer, attachments, skills, agent enablement or turn undo.
- `chat_result` is published only for turns sent through `app chat` (`app_chat_turn.rs:132`). `chat_status` covers panel turns too, with `turn_id` null.
- Replies do not stream through `app.json`. It is written at most 4 times a second and holds no transcript.
- `proof_chat` and `editor_action` mailbox commands look useful, but only proof test builds accept them (`app.rs:342,358`).

## Where chat data is stored
- History: `<project>/.plastic/chat/<32 hex>.json`, version 1: title, provider, sessions, rows. One file per conversation, directory mode 0700, atomic rename (`chat/history.rs`, `chat/history/directory.rs`).
- Sessions: `sessions.{claude,codex}.{id,choice}` in that file. The provider CLI keeps the real transcript in its own store; Plastic only passes the resume id.
- Model choices: default per project in `<project>/.plastic/app.json` under `chat_models`; the choice used by a session is in the history file.
- Provider settings: `~/Library/Application Support/plastic/agents.json`, two booleans, at most 4096 bytes. A missing key means enabled.
- Undo blocks: memory only (`Row::Edits`, `process::Change`, `UndoBlock`). The history file keeps just the count and an "undone" flag, so Undo is gone after a restart. The snapshots are `<project>/.revs/N.json`; each turn writes with its own `PLASTIC_WRITER=chat:<hex>`.
- Queue, draft, attachments, skill toggles and a blocked draft: memory only.
- `app chat` receipts: `started.json` and `result.json` in a private `.plastic/plastic-cli-*` directory that the client owns.

## Chat files with no gpui types (tests aside)
- `chat/`: activity, attachments, f2_codex, f2_provider_settings, f2_questions, history, history/directory, models, process, queue, skills, stream, supervisor. Also `app_chat.rs`.
- Half and half: `app_chat_turn.rs` (`impl Conversation` is pure, `impl Preview` is not) and `chat.rs` (`Model`, `Row`, `Conversation` are pure; `Chat`, `HistoryView` and rendering are not).
- gpui: `chat/f2_chat_answers.rs`, `chat/dashboard.rs`.
- To move the pure part out: most items are `pub(super)`; `process.rs` needs `graphic_edit`, `repo_root`, `validate_fps` and `app::read_project`; `PendingQuestion` holds an `editing::TextField`, whose `key` takes a gpui keystroke.

## Surprising behaviour
- After an example prompt or Restore request the composer is single-line: Shift+Enter sends, and pasted line breaks become spaces.
- Steer stops the running turn. Stop leaves the queue, so the next message starts. New chat clears the queue and stops; Close does neither.
- Retry on the "No enabled local agent" card sends the current draft.
- A turn with over about 20 saves loses its Undo, because `.revs` keeps 20 revisions (`history.rs:14`).
- Model and effort lock once a session exists, but `app chat --model` still changes them by starting a new provider session.
- `app chat` is refused while the export sheet, a prompt, a background chat, or a blocked draft is open.
- Canvas FPS in the export sheet edits the project. The nearby frame rate control only affects the file.
- Two preset rows: "Export preset" sets everything; "Delivery preset" sets size, aspect and fps. Both save at once. Kind, GIF, loudness, subtitles, watermark and path are never saved.
- Quality names differ: Very Low and Low are 1 and 4 Mbps in the sheet, 2 and 5 in the CLI. Use `--bitrate`.
- Default fps is Auto in the sheet, 30 in `plastic export`, and the project rate in MCP.
- Export always runs quick verify first and stops on warnings, so a phone needs the warnings page. The mailbox publishes only their count, as status text.
- Including media with a timeline makes the export impossible to cancel.
- `dl1_editor_export.rs`, `r7_export_diary.rs` and `v1_videotoolbox_save.rs` are tests; they have no user actions.

## Catalogues the phone needs
- Models and efforts: `Catalog::discover`, `chat/models.rs:80`, by running the installed CLI. Skills: `chat/skills.rs:9`.
- Prompt presets (7): `chat/dashboard.rs:18`. Example prompts (3): `chat.rs:2001`.
- Export presets: `crates/plastic-render/src/delivery.rs:94` (the sheet shows 3 of 5). Delivery presets: `panels.rs:2599`.
- Formats and codecs: `u7b_export_dialog.rs:210`. Sizes, aspects, rates, quality: `panels.rs:295-301`. GIF rates and palettes: `crates/plastic-render/src/r2_raster.rs:10`.
- Range strip pictures: the Mac thumbnail cache, through `video_range_thumbnail_keys` and `gif_thumbnail_keys`.

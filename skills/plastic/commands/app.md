# The editor window

```sh
plastic app open ./demo.plastic
plastic app open ./demo.plastic --focus
plastic app switch ./demo.plastic
plastic app close ./demo.plastic
plastic app context
plastic app context ./demo.plastic
plastic app seek 12.5 ./demo.plastic
plastic app seek 12.5
plastic app play ./demo.plastic --rate 1.5
plastic app pause ./demo.plastic
plastic app sleep ./demo.plastic
plastic app wake ./demo.plastic
plastic app select ./demo.plastic clip
plastic app reload ./demo.plastic
plastic screenshot ./demo.plastic editor.png
plastic screenshot editor.png
plastic app screenshot ./demo.plastic --out editor.png
```

`app open` opens one window per project. If the window is already open, the command wakes it. Nothing comes forward unless you pass `--focus`. Top-level `open` uses the same focus rule and waits if it launches a window.

`app switch` wakes an open project and brings its window forward. Use it only when the user asks to see that project. `app close` closes a clean window without bringing it forward. If the window has unsaved edits or an export in progress, the command refuses to close it.

MCP uses `open_in_app` to open a window and `app_command` with `cmd: "switch"` or `cmd: "close"` for an open window.
MCP also exposes `seek`, `play`, and `pause` directly. These commands return an error if the editor refuses the request, such as while a dialog is open.

Use `--rate` on the CLI or a numeric `rate` in MCP. The supported values are `1`, `1.25`, `1.5`, and `2`. If you omit the rate, the editor keeps the current rate for that window. Preview speed does not change the saved project or exports.

If playback stutters on code graphics, the user can lower **Quality** above the viewer, or in the Playback menu, to 75% or 50%. Lower quality draws only code graphics smaller, stays set for later sessions, and does not change the saved project or exports. `app context` reports it as `preview_quality`.

In the editor, use the speed picker next to Play or the Playback menu. Press Shift+. to go faster and Shift+, to go slower.

```json mcp
{"name":"play","arguments":{"project":"./demo.plastic","rate":1.5}}
```

```json mcp
{"name":"app_command","arguments":{"cmd":"play","project":"./demo.plastic","rate":2}}
```

Run `plastic app context` to list open windows and inspect the front one. With no window open, it reports `running: false` and an empty `windows` list. If you omit the project from `seek`, `play`, `pause`, `sleep`, `wake`, `close`, `export`, or `screenshot`, the command uses the front Plastic window. `seek` takes timeline seconds and still accepts the project-first order. `select`, `reload`, and `switch` need an explicit project on the CLI.

Only the active Plastic window sends sound to the speakers. Playback continues silently in background windows. If another app is active, every Plastic window is silent.

Screenshots show the window, not a clean video frame. They require macOS Screen Recording permission. Use `plastic look ./demo.plastic --at 12.5` for a clean frame without a window capture.

## Send a prompt to Chat

Send a prompt to the Chat panel of a project that is already open. The command does not bring the window forward or take keyboard focus. If the panel is hidden, open it to see the turn.

```sh
plastic app chat ./demo.plastic "Move the opening title one second later" --agent claude --wait --timeout 120
```

Use `--agent claude` for Claude Code or `--agent codex` for Codex. If you omit it, the command uses the provider selected in Chat. Use `--model` and `--effort` to override the model and reasoning effort for this turn. If an override changes the choice for a resumed provider, Chat starts a new session with that provider. The command leaves any unsent draft and attachments alone.

Without `--wait`, the command returns the turn ID and any running tools after the provider accepts the prompt. With `--wait`, the report includes `reply`, `tool_calls`, `revision_before`, `revision_after`, `edit_count`, and a `status` of `done`, `error`, or `cancelled`. The two revision IDs identify the saved timeline before and after the turn. The edit count includes only edits from the turn.

Read the current turn or the latest app chat report with `plastic app chat status ./demo.plastic`. Each entry in `running_tools` has a name and `elapsed_seconds`. If a tool reports progress, the entry also has progress text or counts. Match the turn ID if you started the turn from the CLI or MCP.

### Answer a question from Chat

The Chat agent can stop and ask a question. While it waits, `status` reports `"status": "awaiting_answer"` and a `pending_question` object. `--wait` also returns this report as soon as the question appears; it does not wait for the timeout.

```json
{"status": "awaiting_answer", "turn_id": "42", "agent": "claude", "running_tools": [],
 "pending_question": {"id": "claude:ask-export", "questions": [{"header": "Export", "question": "Where is the round 2 export file?",
   "multiSelect": false, "isOther": true,
   "options": [{"label": "Desktop", "description": "The usual export folder"},
               {"label": "Downloads", "description": "Where the browser saved it"}]}]}}
```

Answer it with `--answer`:

```sh
plastic app chat ./demo.plastic --answer Downloads --wait
```

If the text matches an option label, the answer selects that option. Case does not matter. Other text is sent as a free-text answer, the same as **Other…** in the panel. This works only if `isOther` is `true`. If the question has more than one part, give `--answer` once for each part, in order. A plain prompt does not answer the question: Chat stays busy until you answer or stop the turn. With `--wait`, the command returns the final report, or the next question if the agent asks another one. If no question is waiting, `--answer` fails with "Chat is not waiting for an answer."

To stop the active turn, use the Stop button or run `plastic app chat --stop ./demo.plastic`. The editor stays open and keeps the edits already applied. Chat still offers Undo for those edits if no later change blocks it. The stop command can return `stopping` before the turn exits. Use `status` to read the final report.

If the provider fails during a turn, the report has `status: "error"`. If Chat refuses the prompt, the command returns an error. The wait defaults to 300 seconds after delivery. If the wait times out, the editor keeps running the turn and shows its progress in Chat. Do not submit the prompt again just because the wait timed out.

MCP uses the same command with `wait` set to `true` by default. Set `wait` to `false` to return the turn ID without waiting for the reply. The optional `timeout` is in seconds. Use `cmd: "chat_status"` to read progress or `cmd: "chat_stop"` to stop the active turn. Use `cmd: "chat_answer"` with `answers` (one string for each question part) to answer a pending question.

```json mcp
{"name":"app_command","arguments":{"cmd":"chat","project":"./demo.plastic","prompt":"Move the opening title one second later","agent":"claude","timeout":120}}
```

## Sleep and wake a project

`sleep` releases the preview renderer, decoders, and memory caches. Pause playback, close any source preview, and wait for exports or caption jobs before sleeping. The window stays open, and unsaved edits stay in memory.

`wake` restores the preview at the same frame without starting playback. Neither `sleep` nor `wake` brings the window forward. `seek`, `play`, `pause`, `select`, `reload`, `screenshot`, and `export` wake the preview before they use it.

Plastic keeps four previews ready when possible. If more than four are ready, it sleeps the least recently active preview that is not busy. It keeps unsaved edits in memory, even when it releases the preview resources.

`app context` lists sleeping windows without waking them. When you name a project, `app context` and `look` wake it if Plastic put it to sleep automatically. They leave it asleep if you used `app sleep` yourself.

Both commands return the project, `asleep` and the current preview cache sizes in `resources`. Calling either twice is safe. They exit with code 3 when Plastic is not running or the requested project has no open window. MCP exposes the same commands through `app_command`, for example:

```json mcp
{"name":"app_command","arguments":{"project":"./demo.plastic","cmd":"sleep"}}
```

```json mcp
{"name":"app_command","arguments":{"project":"./demo.plastic","cmd":"wake"}}
```

## Check a specific project without opening it

```sh
plastic app context ./demo.plastic --json
```

The reply identifies the project and reports `running: false` when its window is closed. The command does not open a window.

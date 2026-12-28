# iPhone remote: how it works

The phone shows the interface. The Mac does the work. `plastic-preview --remote-service` runs on the Mac without a window and reuses the window's own functions.

```
iPhone                                    Mac
SwiftUI ── Editor ── MacLink ══ TLS 1.3 ══ plastic-remote (who may connect)
              │                               │
              │  control: JSON requests       ├─ remote/control.rs ─ session.rs ─▶ project.json + .revs
              │  events: changes, jobs        ├─ remote/<feature>.rs ─▶ core ops, or `plastic` CLI jobs
           Player   preview: stills, H.264, AAC ─ remote/player.rs ─▶ the window's renderer
```

An open Plastic window is a second editor of the same project. Each side saves to `project.json` with a revision check, and the window merges what it finds there.

## Control channel: `GET /v1/control` (WebSocket)

Request `{"id":1,"method":"edit.apply","params":{…}}`. Answer `{"id":1,"result":…}` or `{"id":1,"error":"text for the user"}`. Events have an `event` field and no `id`.

- `edit.*` requests run in order, one at a time. Everything else runs side by side.
- Every edit carries `op`, an ID the phone makes up. Sending the same `op` again returns the first answer and changes nothing, so the phone resends after a lost connection. The project keeps the last ones on disk (`.plastic/remote-receipts`), so this also holds after a restart of the service and after its history has let go of the edit.
- `edit.apply {project, op, label, ops}`: `ops` is a list of `plastic_core::ops::Op` (`{"op":"patch","item":"…","set":{…}}`). The list is one undo step.
- `edit.undo`, `edit.redo {project, op, seen}`. `seen` is the revision that the phone showed; the Mac refuses the step when another writer has saved since, because the newest step may be theirs. A feature adds its own `edit.<name>` with the same rules; the phone sends every one of them through `Editor.perform`, which keeps the edit on disk until the Mac answers.
- `project.changed` carries `base` and `revision`, then only what changed: `items` (`track`, `item`), `removed`, `tracks`, `media`, `media_removed`, `markers`, `canvas`, `name`, and `op` when the change is this phone's edit. If `base` is not the phone's revision, it loads `GET /v1/projects/{id}` again. A change of more than 128 KB goes out as `resync` instead: the phone then fetches the project compressed and beside this channel, which stays free for answers.
- `project.open` answers with the revision. A phone that already has it does not load the project again after a short drop.
- `hello` carries a protocol number. With another one the phone does not go online and keeps its edits.
- `job.changed {job}` reports long work: `state` is `running`, `done`, `failed` or `cancelled`.

Times are flicks (705,600,000 per second). Playback positions are frame numbers, never seconds: a seek in seconds can land one frame early.

## Preview channel: `GET /v1/preview?project={id}` (WebSocket)

Phone to Mac: `seek {gen, frame, quality}`, `play {gen, from, to, kbps, half_rate}`, `at {frame}`, `draft {ops}`, `draft_text {item, text}`, `stop`. Without `to`, playing goes on to the end of the project, also after an edit. A draft is an unfinished edit, such as a drag: it changes the picture and saves nothing. For a slider in Adjust the Mac first sends the edit with its numbers left open: `{"$":[c,k,…]}` means `c + k·v + …`, and `{"#":…}` the same as a whole number. So the phone draws each step of a drag itself, and the release saves the same thing.

Mac to phone, binary: kind (1 still JPEG, 2 H.264 access unit, 3 AAC), flags (1 = keyframe), two zero bytes, `gen` u32, position i64 (frame, or 48 kHz sample for sound), payload. Sound starts with two f32 peaks. `gen` changes with every seek and play; older data is dropped.

## Rules for new features

- The Mac owns the rules. A phone view never copies a range, preset list or default: it asks for them.
- A phone names things by ID. It never sends a path, a shell argument or an option string. Mac code checks every value against a list or a range before it reaches a command line.
- Files from the phone come in only through `remote/upload.rs` and the chat's own uploads. Files that are already on the Mac come in only through `remote/media/mac_files.rs`, which names each file by an ID it gave out itself, and shows a fixed set of folders only when the user allowed that at the Mac. Every file that goes to the phone is sent by `remote/files.rs`.
- Long work is a job (`remote/jobs.rs`). It outlives the connection.
- Errors are sentences for the user: what happened and what to do.

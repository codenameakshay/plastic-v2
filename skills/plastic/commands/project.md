# Projects

## Find and rename a project

```sh
plastic project list
plastic project show ./demo.plastic
plastic project rename ./demo.plastic "First cut"
plastic project show "first cut"
```

The library defaults to `~/Movies/plastic`. Set `PLASTIC_LIBRARY` to change
it, or pass the global `--root <dir>` flag to override it for one invocation.
For example, `plastic --root ./library project list` lists projects from
that library and the current directory. Relative roots start at the current
directory. `~` and `~/…` start at your home directory. Project names resolve
against the selected library.
Each row lists the project ID, display name,
`media_count`, and modification time as Unix seconds in `modified`.

Plastic checks the path first, then an exact ID, then a folder or display name.
Names ignore case and must identify one project.
A rename changes only the display name. The bundle stays in the same folder.

## Create or import a project

```sh
plastic project create "Demo cut" --out ./demo.plastic
plastic project create "Open demo" --open --focus
plastic import "./Demo.bundle" --out ./from-bundle.plastic
plastic new recording.mov --out ./new-cut.plastic
```

`create` makes an empty project, 1920×1080 at 30 fps unless you pass `--width`, `--height` or `--fps` (for a vertical reel: `--width 1080 --height 1920 --fps 24`). Without `--out`, it uses a folder in the library. `--open` launches the window in the background. `--focus` opens the project and brings it forward. `new` starts with one recording on the video track. `import` reads the bundle without modifying it. Imported media can still refer to files outside the Plastic folder.

## Change the canvas

```sh
plastic project canvas ./demo.plastic
plastic project canvas ./demo.plastic --width 1080 --height 1920 --fps 24
```

With no flags it prints the canvas. With flags it changes only those values and saves like any other edit: a revision check, a history entry (so `undo` works), and an open editor merges it. The TSX `<timeline>` tag cannot set `fps`, `width` or `height`; use this command. MCP: `create_project` takes the same `width`, `height` and `fps`.

For a native Premiere project, see [Import a native Premiere project](premiere.md).

## Share one file

```sh
plastic project save-as ./demo.plastic ./portable
```

`save-as` adds `.plasticproj` if the destination has no extension. It writes
one ZIP-format archive with the saved timeline, revision history, transcripts,
and source media, including media linked from outside the bundle. It omits
caches, proxies, local app state, import provenance, and chat-session
attribution. After opening the archive, point `history` and `undo` at the
library copy to list saved edits and restore an earlier timeline.
If a source is missing, Save As lists it for relinking. The archive can still
open with its timeline intact. The destination must not already exist.

The output is not a reference-editor archive.

## Share a local bundle

```sh
plastic project save-as ./demo.plastic ./portable.plastic
```

With a `.plastic` destination, `save-as` uses the same operation as `package`.
It creates a directory, copies source media, and reports files already missing.

## Open or remove a project

```sh
plastic project open ./demo.plastic
plastic project open ./portable.plasticproj
plastic project open ./demo.plastic --focus
plastic project reveal ./demo.plastic
plastic project rm ./disposable.plastic --yes
```

Opening a bundle outside the library, or opening a `.plasticproj` from anywhere,
imports a new `.plastic` copy into the library. You edit the copy. The original
bundle or archive stays unchanged. If a media file is missing, Plastic names
it on stderr and in the `missing_media` array of the JSON result. Its timeline
items stay in place. For the missing file paths in the copy, run
`plastic --json media ls ./path/to/copy.plastic`.
Missing entries have `exists: false`. An existing library bundle opens in place.
Use `--focus` only when you want the editor brought forward.

`rm` moves a valid closed project to macOS Trash. Confirm the target with the user before removing a project. `projects` and `show` remain available as top-level commands.

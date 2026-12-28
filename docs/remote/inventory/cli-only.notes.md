# cli-only: notes

Scope: all 122 clap leaf commands and all 69 MCP tools (`app_command` is split by `cmd`). `cli-only.mcp-*` rows are tools, the rest are commands. `phone_note` has fixed keys for the allow-list: `window | path arg | network | key | writes outside project | phone`.

## Security, for the allow-list
- Block: `source check|apply --eval` (runs the file in Node with full access, even for `check`; tools/tsx-eval/eval.mjs says it is not a sandbox), `update` (builds and installs any git ref), `parity`.
- `project` accepts any path that exists or contains `/`. `media` accepts any file path, not only ids (audio_tools.rs `resolve_source`). The bridge must turn ids into paths itself.
- `--out` is not confined to the project. Exports and `scopes` only refuse project inputs (render/src/export.rs `ensure_output_does_not_replace_sources`), so they can overwrite other files. `transcript export` has no check at all and can overwrite project.json.
- URLs: `media add`, `download` and `capture` accept any host, including localhost and private addresses. `media add` and `download` also take `file:///`. `--browser` reads browser cookies; `--cookies` reads any file.
- `source apply` and MCP `apply_timeline` read any media or LUT path named inside the TSX.
- `media add` and `media proxy` write to `<bundle>-proxies`, a sibling of the project folder.
- User-wide writes: `fonts install` (~/Library/Fonts), `skills install` and `mcp install` (agent configs), `audio separate --setup` (about 2.2 GB), `download --update`.
- Keys: ElevenLabs (ELEVENLABS_API_KEY or Keychain `elevenlabs-api-key`), Pexels (PEXELS_API_KEY or Keychain `pexels-api-key`), Codex login for `generate image`. They stay on the Mac.
- `app chat` starts an agent that can edit the project and run tools, so it widens any allow-list.
- Hidden argv modes, never expose: `--mcp-tool-worker`, `--job-worker`, `--job-render`, `--media-proxy-worker`, `--transcribe-worker`, `--transcribe-supervised`, `--stabilize-worker`. With PLASTIC_IMPORT_PROXY_JOB set, the binary run as `ffmpeg` acts as a proxy wrapper.

## Surprising behaviour
- `edit --ops` help names 5 ops, but all 14 `Op` variants parse. `edit --ops -` with `--expect-rev` is the best generic edit route. No MCP tool takes Ops; `set` and `edit` have no MCP equivalent.
- `project open` copies a bundle from outside the library into it. `app open` and `open` do not.
- `export` defaults to 30 fps and a 1080-class size; `render` and MCP `export_video` keep the project rate and size.
- `app export` ignores the export dialog: 20 Mbps, codec chosen by extension, existing files refused. It includes unsaved edits.
- `render`, `export` and `preview` can save the project first, because they prepare behind-subject mattes (`--no-mattes` stops this).
- `jumpcut --retakes` also cuts dead air; MCP `remove_words` never does.
- MCP and CLI defaults differ: `make_proxy` 720 against 1080, `transcribe_media` words against text, `look` every 0.5 s against 1.0 s, chat `wait` true against false.
- `graphic --check` and `media ls --all` do nothing. `voices --limit` is ignored for macOS voices.
- `project rm` uses the macOS Trash; the window uses `<library>/.project-trash`.
- `app reload` discards unsaved edits. `app select` takes one item and cannot clear; the mailbox accepts null.
- Window undo is in memory. `history` and `undo` read saved revisions, which the window does not list.
- MCP `preview` becomes a job after 170 s and `export_video` after 4 s. Poll `job_status` with `wait:false`.

## Edits that bypass Op
Direct writes to `Project`: canvas and name, `reframe`, `captions` and `transcribe --captions`, `grade`, `color auto`, `retime` ramp and interpolation, `audio fx|duck|normalize|sync --apply|clean|compress`, `media stabilize --apply-all`, beat markers and pulse, `verify --fix-joins`, `jumpcut`, `source apply`, and every new media record (`ops::add_media` is a function, not an `Op`). All save through plastic-core history, most with a revision check. Pure Op routes: `set`, `edit`, `freeze`, `fx set`.

## Reuse
plastic-cli has no lib target, so `cli` functions in the `reuse` column cannot be linked by a bridge crate. Either call the binary with `--json`, or move them to a library first: `set_captions`, `reframe`, `make_cutout`, `place_sound`, `place_code_graphic`, `edit_fx`, `mark_beats`, `pulse_on_beats`, `retime_cmd::edit`, `library::list`, `jobs`.

## Live control
The editor publishes `<project>/.plastic/app.json` (at most 4 times a second) and reads `<project>/.plastic/command.json`; the protocol is at the top of preview/src/app.rs. CLI calls hold `command.lock` and wait up to 5 s, so a bridge should use the mailbox directly. The mailbox also has `snapshot`, which `look` uses to see unsaved edits.

## Data the phone needs
- Caption presets: plastic-render caption.rs `preset_ids()` (22 editorial ids first, then legacy). The CLI lists them only in an error message.
- Shaders: 50 presets in 4 groups, assets/shaders/catalog.json via core `shader_presets::catalog()`. No CLI command lists them.
- Transitions (25) and text animations (22): core motion.rs `TRANSITIONS`, `TEXT_ANIMATIONS`. No CLI command lists them.
- Motion templates: `plastic motion list` (15 v2, 6 legacy). Recipes: `plastic recipes list` (40).
- Delivery presets (5): plastic-render delivery.rs `PRESETS`. Voices: `plastic voices`. Installed fonts: only the window lists them (panels.rs `all_font_names`).
- Media posters and strips: `derivatives` in `plastic --json media ls`. Waveforms: `audio levels`. Picture: `look` for stills, `preview` for a playable file.

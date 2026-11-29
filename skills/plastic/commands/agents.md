# Agent setup

```sh
plastic doctor
plastic skills install --agent all --dry-run
plastic skills install --agent all
plastic skills install --dir ./.agents/skills/plastic
plastic mcp install --agent all --dry-run
plastic mcp install --agent all
plastic docs
plastic update
```

`doctor` reports paths for FFmpeg, FFprobe, Whisper, Node, yt-dlp, Chromium, the code renderer and its Node dependencies, and the Whisper model. It exits nonzero if a required check fails. The yt-dlp path is optional. `doctor` does not run or install yt-dlp. If the renderer dependencies are missing, run `npm ci --prefix tools/code-render` from the checkout.

The skill installer copies the bundled guide and reference files. It links the running binary under `~/.local/bin` and reports whether that folder is on PATH. Use a binary in a stable location with `plastic-preview` beside it if you need the window. Plastic finds the Node and Swift helpers in the checkout containing the binary. If you move the checkout, rerun both installers to update the absolute executable paths. If the binary is outside the checkout, set `PLASTIC_HOME` to the helper checkout.

`--dir` takes one or more exact skill directories. It copies the guide and reference files there without creating a binary link or updating the default skill directories.

Without flags, `update` requires a clean checkout on `main` and pulls from `origin`. It refreshes the renderer's Node packages if the lockfile changed. It builds both binaries and installs them in `~/Library/Application Support/plastic/bin`. A running copy keeps working. Plastic then runs both agent installers from the new location. Use `--no-pull` to use local Git refs or `--no-register` to skip the agent installers.

Use `plastic update --check` to count commits on `origin/main` that are not in the installed build. It does not change the checkout, build binaries, or install anything. If an older install has no recorded commit, run a foreground update once to record it.

Use `--to <version>` to install a Git tag, branch, or commit ID. For example, `plastic update --to main` builds the main branch in a separate checkout and leaves your current branch, refs, and edits alone. If the build fails, the installed binaries and their record stay intact. Keep the checkout under `~/Library/Application Support/plastic/update-checkouts` while the installed build uses its helpers.

Use `plastic update --background` to start a detached update. The result includes the path to a log with the build output and the final result or error. You can use `--background` with `--to`, `--no-pull`, and `--no-register`.

The MCP installer writes a stdio server named `plastic` to Claude Code, Codex, and Cursor user configs. It does not run the Claude CLI. Both installers honor `CLAUDE_CONFIG_DIR` and `CODEX_HOME`. The `agents` target is a skill folder, not an MCP client.

The installers do not replace user-owned entries. Uninstall removes only unmodified files and entries recorded in `~/.local/state/plastic/install.json`. If Codex stores all its servers in one inline `mcp_servers` table, convert it to named tables before installing. Restart your agent after installing.

```sh
plastic skills install --agent codex --uninstall
plastic mcp install --agent cursor --uninstall
```

Use `plastic mcp` to start the server directly. It expects one JSON-RPC message per line. Call `tools/list` for the installed schemas. Tools run one at a time with a 30-minute timeout. For longer jobs, use the CLI or set `PLASTIC_MCP_TIMEOUT_SECS` in the server environment.

## Refresh parity in the Plastic checkout

After a merge, build the release editor and CLI separately.
Build `plastic-cli` last so that it matches the verifier builds. Then run:

```sh
target/release/plastic parity --fast --svg docs/parity.svg --readme parity/STATUS.md
```

Fast mode runs non-GUI verifiers fresh. It carries a GUI receipt only
when the verifier ID, command, editor binary, GUI harness, and declared
inputs match the last full run. Stale GUI receipts leave obligations open.

During an away window or nightly, run `target/release/plastic parity --full`
in the same checkout. Omit `--full` to use the same default mode.
An unfiltered full run without skips replaces the gitignored receipt store
at `parity/.receipts/gui.json`.

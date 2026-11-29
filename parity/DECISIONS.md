# Parity ledger decisions

## Filler cuts and crossfades

An explicit filler list replaces the default list. Standalone "like" and
"right" still need a filler cue from the same source passage. Empty entries
are rejected. A list that matches no words leaves the project unchanged.

Filler cuts use a centered 15 ms equal-power audio crossfade when the
source handles allow it. Each handle reads up to 7.5 ms past the visible
trim, within the original clip and its measured quiet or energy-dip
window. Loud audio without a dip does not supply a handle. If the
handles are too short or an authored fade meets the
splice, use short edge fades and keep any authored fade. The blend does
not ripple the timeline, move the cut, or shift audio against picture.

## Scope and evidence

The baseline is the shipped reference editor app, the read-only installed
project declarations, and the supplied CLI and MCP crawls. The CLI crawl
is reconciled against a fresh recursive `app … --help` walk. An alias has
its own row, but short and long spellings of the same option share a row.
The built-in `--help` flags and implicit `help` commands have no rows.
The help pages provide evidence for the actions and options they list.
The packaged registrations exposed one extra alias, two hidden
commands and a hidden update flag. The crawl invoked only help for
the extra commands. The packaged MCP also has preview and recipe
registrations that did not appear in the runtime crawl.
The Plastic crawl and gap brief guide candidate mappings. Existing tests
must still prove the obligation. The current owner exclusion list takes
precedence over the older gap brief's list.

Evidence paths are relative to `the reference app's resources` or,
for `dist/`, to the extracted ASAR. `crawls/` refers to the supplied
scratch crawl directory. `app … --help` describes a reproducible command,
not a source file. A trailing number is the zero-based UTF-8 byte offset
where the quote starts. Quotes use normalized whitespace. Escaped
JavaScript strings cite their source spelling. Asset evidence cites a
packaged file name and checks that the file exists. Bundle evidence
uses a SHA-256 and a glob so it does not disclose account IDs or project
paths. Quotes are short
identifiers or labels. The ledger contains no bundled app or project code.

The earlier REA JavaScript extraction found no IPC in the preload.
The direct static string and Babel AST pass found three transport
channels in the preload and main. The ledger enumerates transport
channels separately from the literal methods and events of the
multiplexed app bridge. An IPC row calls for equivalent behavior, not
an Electron implementation in Plastic.

Application menus and editor shortcuts use structural AST anchors.
Panels, inspector fields and export controls come from the editor,
index and named UI chunks. Static strings and binding declarations are
evidence of a surface, not of runtime availability, responsiveness or
reachability. Renamed or dynamically built labels and server-controlled
variants can require a follow-up static pass or runtime proof. The
generated surface is in `editor-surface.json`; worker-owned
`ui.json` and `audio-joins.json` are not written by these scripts.
Generic dialog copy such as “Continue”, example placeholders, CSS
utility strings, and sample hex values have no separate rows. The
underlying controls, parameter choices, actions and shortcuts remain.

The TSX inventory takes the union of bundle declarations, the source
guide and parser/serializer evidence for fields absent from the
declarations. JSX members inherited through interfaces appear on each
applicable element. If a worker copies a literal field through, that
does not prove its effect or its supported value range.

## Editor and IPC triage

`editor-surface.json` counts editor behaviors. Use one stable `ui.*` ID
for each behavior. Fold menu items, shortcuts, tooltips, accessibility
labels, parameter choices, and IPC calls into that ID when they describe
the same behavior. Keep separate IDs for distinct actions. For example,
trimming a clip to the playhead does not delete a timeline gap.

Read the source around each extracted byte offset. If the same label
comes from different controls, assign each occurrence to its own feature.
If one raw row mixes in-scope and excluded controls, split its evidence
by offset. For example, the Privacy switch is an editor setting even
though its IPC channels have a telemetry prefix.
For shader presets, use the surrounding preset declaration. Keep the
short quote and original file and offset. The triage retains every
distinct source citation from both original inventories.

The `notes` field holds the exclusion reason because the schema has no
separate `reason` field. Use the `not-a-feature:` prefix. Exclusions
cover generic labels and headings, error and status copy, duplicate
accessibility text, debug and renderer diagnostics, telemetry and survey
copy, updater UI, onboarding examples, promotional and referral copy,
and owner-excluded workflows. Keep an unclear editor behavior open.

Move a feature-specific IPC channel to the feature's `reference_evidence`.
Keep shared routers, internal caches, telemetry delivery, updater, auth,
diagnostics, and owner-excluded services in the IPC file for audit.
The IPC file contributes no in-scope obligations.

Compare Plastic's behavior, not its framework or naming. Map a GUI
verifier only when its assertions cover the behavior or a stated part
of it. PR #19 supplies the isolated `gui-proof:STEP` entry point.
Before it lands on a checkout, the runner reports those steps as not
runnable and counts their partial claims as open. A verifier for a
related CLI or model operation does not prove an editor workflow.

The ASAR extractor produces raw inventory. Run it into a scratch
directory for future audits. Do not replace the triaged ledgers with
its raw output. The runner filters by the row's area, so use
`--area ui` for the editor surface and `--area ipc` for IPC.

## Exclusions set by the owner

- Hosted generation of video, characters, ElevenLabs voice, music and SFX.
- Footage, music and SFX library search.
- ElevenLabs voices and cloning.
- Auth and sign-in, including account entitlement checks for cloud use.
- `export --cloud`.
- Director.
- Restoring a cloud copy of project media (`ui.project.recovery.cloud-copy`), under the cloud
  exclusion (user decision, 2026-11-24).

Hosted image generation was not on the exclusion list. Local voice
cleanup, transcription, matting, recipe reuse and generation-job
management that also applies to images remain in scope. A local
substitute can satisfy an obligation without copying a hosted
implementation.
The stock sound browser and hosted voice browser carry their owner
exclusions in the UI ledger. A recipe, local audio edit, local export,
cloud conflict recovery, or chat control shared by other agents is not
excluded because of a nearby hosted feature or a product label.

## Runner defaults

> Adaptive concurrency: before starting each heavy job (worker build, review, test suite, benchmark, whole-library export), read HIDIdleTime with `ioreg -c IOHIDSystem | awk '/HIDIdleTime/ {print int($NF/1e9); exit}'`. If it is at least 600 s, the user is away: run up to 6–8 heavy jobs, plus benchmarks and whole-library export runs. If it is under 60 s, the user is active: start no new heavy jobs and drop back to about 3. Running jobs are never killed. Everything runs at low priority (`taskpolicy -b` or `nice`).

- Run from the repository or a directory below it. Validate all area
  files and reject duplicate IDs before filtering. Area and ID filters
  are exact and combine with AND. An empty selection is an error.
- Run distinct verifier IDs from rows that are neither `excluded` nor
  `deliberate`, in sorted order. The verifier ID selects the executable
  and arguments. Optional `cmd`
  records the derived command verbatim and must match it. It is not
  shell input. A conflict anywhere in the ledger is not runnable, even
  if a filter omits one of the conflicting declarations.
- Cargo integrations use `cargo:CRATE::TARGET::TEST`. Library tests
  use `cargo:CRATE::lib::MODULE::TEST`. CLI binary tests use
  `cargo:CRATE::bin/plastic::MODULE::TEST`. Test names are exact.
  The runner batches names into one release test process per package
  and target. That process runs the exact names one at a time. Cargo
  uses the lockfile and runs offline with at most six build jobs.
  On macOS, it runs with `taskpolicy -b nice -n 10`. A missing,
  ignored, or failed test cannot verify an obligation. A failed test
  does not invalidate another test's pass in a complete batch result.
  An abnormal exit invalidates the entire batch, even if the binary
  printed a summary before it exited.
- A `node:FILE::TEST` verifier names one top-level test in a
  repository-relative file. The test and every selected subtest must
  pass without skips or TODOs. Build the CLI first for suites that use
  it (or set `PLASTIC_BIN` to the intended binary).
- A `gui-proof:STEP` or `gui:STEP` test requires a real `--only`
  option and a pass for that exact step. The runner limits GUI proofs
  to two at a time. Each uses a private temporary directory, project,
  cache, and socket. Proof input and window capture target
  the proof's own editor process. On failure, the proof directory and
  its sibling `runner.stderr.log` stay on disk. A verifier must not need
  to run an unrelated edit, chat session, or export before its own check.
- `--jobs N` limits concurrent verifier jobs. The default is half the
  available CPUs, rounded down, with a minimum of one and a maximum
  of six. A Cargo batch counts as one job.
- Each job has five minutes, including startup and output capture.
  The runner stops only that job's process group on timeout.
  Receipts omit execution times and raw child output. The JSON report
  marks receipts `ran`, `carried`, or `not-run`. It gives each carried
  receipt a source run ID, UTC date, and age in seconds at report time.
  A fresh attempt has age zero. Report items and receipts are sorted by
  ID. Runs that publish to the same directory take turns writing.
- With no mode flag, parity carries passes with matching input keys.
  It runs the verifiers that have no matching pass. `--full` ignores
  all saved receipts. `--fast` also reuses matching passes, but it
  never opens GUI windows. For the cache and the nightly job, see
  [Verify and refresh one row at a time](#verify-and-refresh-one-row-at-a-time-2026-11-22-user-decision).
- Use `--skip-kind` to omit `gui`, `node`, or `cargo` from a diagnostic
  run. Repeat the option to omit more than one kind. Skipped receipts
  do not count as proof. This option does not work with `--fast`.
- Outside critical-only reports, a failed, timed-out, stale, skipped, or
  missing receipt leaves its row partial and marked `needs_reproof`.
  A pass does not promote an open or
  partial ledger claim. The report preserves both statuses.
- An unfiltered run writes `parity/REPORT.md` and `parity/REPORT.json`.
  A filtered run writes `parity/REPORT.filtered.md` and
  `parity/REPORT.filtered.json` to preserve the last unfiltered report.
  `--report` changes the Markdown path and places the JSON report
  next to it. Neither output can be a symlink or become a ledger
  input. Reports are local artifacts. The command exits successfully
  if it evaluates the ledger and writes the reports, even if gaps remain.

## Disk and machine budget

Set by the owner's supervisor on 2026-11-20. It replaces the job counts and the 40 GB floor above. The Mac is the user's daily machine, and other projects share its disk.

- **Disk:** heavy jobs (build, test suite, parity run, export) follow the free space on `/System/Volumes/Data`:
  - **33 GB or more:** the normal away budget applies.
  - **24–33 GB, serial low-disk mode:** exactly one heavy job runs at a time, with `cargo -j 6`. Order the slot so it frees space as it goes: finish and land the PR closest to merging first, then delete its worktree and `target/`.
  - **Under 24 GB:** freeze every heavy job.
  - A job guard (`.local/quiet-guard.sh`, priority in `.local/jobs/order.txt`) freezes and thaws jobs to match, and applies quiet mode while the user is active.
- **No shared build folders:** each worktree builds into its own `target/`. A shared `CARGO_BUILD_BUILD_DIR` was tried on 2026-11-21 and removed: on cargo 1.99 it mixed workspace crate artifacts between worktrees, so a build linked another branch's code.
- **GUI proof floor:** `tools/gui-proof/run.py` refuses to run below `PLASTIC_GUI_MIN_FREE_GIB` GiB free (default 30). Change it through the environment, never by editing the threshold.
- **Concurrency:** at most 2 heavy builds at a time, whatever the idle time. Delete a worktree's `target/` as soon as its PR merges. A `cp -c` clone of `target/` is free only until its first rebuild.
- **Target folders:** don't share one `CARGO_TARGET_DIR` across branches. Every branch writes `target/release/plastic` and `plastic-preview`, and tests run those paths, so a shared folder would test another branch's binary.
- **Quiet mode** applies while the user is active (HIDIdleTime under 10 minutes):
  - Nothing visible or audible: no editor or GUI-proof launches (even with `--no-activate`), no playback benchmarks and no notifications. Parity runs use `--skip-kind gui`, and GUI receipt refreshes wait for the next idle window.
  - At most 1 heavy job, under `taskpolicy -b nice -n 20`, with `cargo -j 4`. Pause the rest.
  - No new worktrees, and no exports longer than a short range.
  - Light work continues: reviews that don't build, ledger and docs edits, and merges of green PRs.
  - Re-check the idle time before every job start, and return to the normal budget once it reaches 10 minutes.

## Workflow-critical obligations

Set on 2026-11-21, when the user switched their real workflow from the reference editor to plastic. `parity/workflow-critical.json` lists the obligations the user's real reference editor work depended on, each with the reason. Close those before any other row. The `parity/STATUS.md` heatmap block shows `workflow-critical: N/M verified`.

- **Source:** the user's Claude Code sessions in their bundles and video folders (app verbs, flags and doc topics); the TSX of their 10 real projects, printed after a read-only import; the Prompting habits brief; and the user's own library projects. A local script, kept outside the repo because it reads the user's session transcripts, regenerates the file.
- **Left out:** hosted generation (excluded by decision), GIF, Premiere, Final Cut and watermark export (the user exports MP4 only), chat attachments and recipe videos. Also the reference editor's tab lifecycle (asleep tabs, silent background tabs, separate tabs): plastic opens each project in its own window by design, and the user's sessions never depended on tabs.
- **Validation:** each ID must name a ledger row that is neither `excluded` nor `deliberate`, and have a non-empty string reason. Parity cannot use the tag file as an output path.
- **Critical refresh:** `--critical` runs each non-GUI verifier fresh. Publication requires a pass or a witnessed failure from each one. By default (`--gui auto`), parity checks for 600 seconds without physical input at startup and before each GUI step. If a check fails, parity carries matching receipts for the GUI steps it has not started. Use `--gui carry` or `--skip-kind gui` to skip all GUI launches and idle checks. `--gui fresh` requires the idle window and cannot carry receipts or skip GUI. For the refresh script, set `CRITICAL=1` and optionally set `CRITICAL_GUI` to choose the mode.
- **Pending GUI proof:** A GUI receipt counts only if it passed and still matches the binaries, source, harness, verifier inputs, command, and obligation bindings. A row without a valid GUI result stays open. `parity/STATUS.md` appends ` (K pending GUI proof)` when any critical rows are waiting for GUI proof.
- **Cached reports:** `--from-report --readme` uses the current tag file with the cached verifier results. If the tag file is absent, parity omits the line. If a tag is invalid, parity stops before it writes the heatmap files. Changes to valid tags do not require a new verifier run.
- **User decisions (2026-11-21):**
  - **Deferred:** these leave the workflow-critical list and stay open in the ledger.
    - Caption translation (`ui.panel.captions.translate`): treated as a hosted feature.
    - Live unsaved `look` (`doc.command.look.live-parity`): reversed later the same day; see the second decision below.
    - Background-tab export (`doc.command.export.background-tab-export`): plastic uses windows, and detached CLI export covers the agent path.
    - The remaining rare export codec pairs (`ui.export.presets`): the user exports H.264 MP4.
  - **Deliberate differences:** these leave the list and stay partial.
    - `doc.command.media`: temp and download inputs are copied into the bundle; other external imports stay linked.
    - `doc.command.code.what-the-lint-rejects`: code graphics may mutate freshly created local objects.
  - **Kept, run overnight:** the full-length library exports (`workflow.library.my-agents-have-agents`, `workflow.library.edit-a001-1116536-pm-c001`, `workflow.library.cancelling-my-openai-plan`).
- **User decisions, second round (2026-11-21):**
  - **Live `look` (`cli.look`, `doc.command.look.live-parity`): build it.** When the editor has the project open, `look` renders the editor's live state, including unsaved edits, through the editor-to-CLI channel. Otherwise it renders the saved file. `doc.command.look.live-parity` returns to the workflow-critical list. The channel stays background-safe: it raises no window and takes no focus.
  - **Project sleep and wake (`doc.command.app`): build a window-based stand-in.** Sleep releases an open project window's heavy resources (decoders, GPU textures and preview caches) and keeps the window open. Wake restores them. `plastic app` and MCP expose both with the same semantics as the reference editor's tab sleep and wake commands. This replaces the tab-lifecycle exclusion above for this row only.
  - **`media rm` keeps owned originals (deliberate difference).** `cli.media.rm` and `doc.command.media.remove-owned-media` leave the workflow-critical list and stay partial. Removing media from a project never deletes the original file, because undo history or another project can still reference it.
- **User decisions, third round (2026-11-22):**
  - **Media preview fullscreen (`ui.panel.media.preview`): code-level proof only.** Window-free tests call the fullscreen button and release logic through a `NativeFullscreen` stand-in. They check that an expanded video requests entry and exit and that background, inactive, shrunk and audio-only previews never toggle. Release only requests exit if the preview entered fullscreen and the window is still fullscreen. It never requests exit for an inactive window or an editor in background mode. The tests do not exercise window event wiring, the macOS fullscreen transition or audible output. The native transition is skipped on purpose because Plastic requires an active window and proofs never take focus.
  - **`.plasticproj` packages keep revision history (deliberate difference).** Single-file Save As keeps saved revisions, so undo works in the reopened copy. The reference editor's package leaves history out. Proxies, caches and lock files are still excluded. `doc.command.project.package-omits-regenerable-files` leaves the workflow-critical list and stays partial.
  - **Empty library projects (`workflow.library.match-cut-sfx-edit`, `workflow.library.untitled-project`): import check only.** Their reference editor timelines are empty, so there is no range to export. The acceptance check is to import a read-only copy, confirm all media resolve and the timeline opens empty, and pass `verify`. This decision does not mark either row verified.
  - **`cli.project` Finder reveal and `--focus`: request-level proof.** Tests prove the exact requests reach macOS's boundary: `project reveal` spawns `/usr/bin/open -R <resolved path>` (captured by an interposed `posix_spawn` with Apple events sandboxed), and `project open --focus` sends `app.activate` for the right PID and project to a recording stub. Nothing is sent to the desktop, so the visible reveal and focus effects are skipped on purpose, matching the never-take-focus rule and the media-preview fullscreen decision.
- **User decisions, fourth round (2026-11-22, non-critical rows):**
  - **Hosted generation (17 rows): excluded** under the hosted-generation exclusion above. Rows: `cli.generate` and its `models`, `status`, `status.cancel`, `status.wait`, `image`, `image.model`, `image.no-wait` and `image.quality` variants; `mcp.generate_image`; `mcp.generation_status`; `doc.command.generate` (base, `.images`, `.waiting-or-not`); `doc.skill.reference.new-footage-voice-and-sound`; `doc.technique.3d-scenes.three-js-or-generated-video`. Local Codex image generation and placement stay in scope and stay verified.
  - **Tab lifecycle (4 rows): build window stand-ins.** `doc.command.app.asleep-tabs-wake`, `doc.command.app.background-tab-silent`, `doc.command.app.separate-tabs` and `doc.command.export.background-tab-export` map the reference editor's tab open, close, switch, sleep, silent-background and background-export semantics onto project windows. The CLI, MCP and `plastic app` commands expose them. Proofs are background-only: no focus, no cursor, no front-app input. This replaces the tab-lifecycle exclusion for these rows.
  - **CLI infrastructure (8 rows):** build `plastic update --check`, `plastic update --to <version>` and a `--root` flag that sets the library root (`cli.update.check`, `cli.update.to`, `cli.root.root`; `cli.update.background` goes with them). `cli.serve`, `cli.serve.host`, `cli.serve.port` and `cli.root.dev` are deliberate differences and stay partial: plastic serves MCP over stdio and builds from source.
  - **Preview fast paths (5 rows):** build proxy-file playback (`doc.command.preview.local-proxy-player-file`), ripple-aware segment reuse (`doc.command.preview.whole-frame-ripple-reuse`) and MCP preview rejoin after a timeout (`doc.command.preview.mcp-rejoin`). `cli.preview.no-fast` and `doc.command.preview.simple-overlay-fast-path` are deliberate differences and stay partial: preview keeps one exact render path, so it always matches export.
  - **Order:** the build work runs after the critical library proofs.
- **New gaps:** add any gap the user hits in real use to the list as soon as it has an obligation.

## Deliberate differences (2026-11-23, user decision)

A row with status `deliberate` is a place where plastic behaves
differently from the reference editor on purpose, by a user decision. It counts as
closed, like `excluded`, but `parity/STATUS.md` and the parity report count it
separately (`N deliberate`), so "out of scope" and "different on
purpose" stay distinct. Its verifiers do not run. The status percentage
is (verified + deliberate) / (verified + partial + open + deliberate).

Each `deliberate` row's notes must link its entry below as
`parity/DECISIONS.md#<anchor>`. Parity refuses to load the ledger if the
link is missing or names a heading this file doesn't have. A deliberate
row can't be on the workflow-critical list. Use a unique, plain-text
`###` heading for each future deliberate decision, then link it from the
rows moved to this status.

### media rm keeps owned originals

`cli.media.rm`, `doc.command.media.remove-owned-media`. Removing media
from a project never deletes the original file, because undo history or
another project can still reference it.

### External imports stay linked

`doc.command.media`. Temp and download inputs are copied into the
bundle; other external imports stay linked instead of being copied by
default.

### Packages keep revision history

`doc.command.project.package-omits-regenerable-files`. Single-file Save
As keeps saved revisions, so undo works in the reopened copy. Proxies,
caches and lock files are still left out.

### Code graphics may mutate fresh local objects

`doc.command.code.what-the-lint-rejects`. The code-graphics lint allows
mutating objects created locally in the same draw call.

### MCP over stdio, no HTTP server

`cli.serve`, `cli.serve.host`, `cli.serve.port`. plastic serves MCP over
stdio and has no HTTP server mode.

### No dev build switch

`cli.root.dev`. plastic builds and installs from source, so it has no
separate dev-build switch.

### One exact preview renderer

`cli.preview.no-fast`, `doc.command.preview.simple-overlay-fast-path`.
Preview keeps one exact render path, so it always matches export, and
there is no fast path to turn off.

### No telemetry

`ui.settings.privacy`. plastic collects no usage data and uploads no
crash reports, so there is no data-sharing switch. The Settings page
has a Privacy section that says so (user decision, 2026-11-24).

## Two editor rows set to deliberate (2026-11-25, user decision)

### Project windows instead of tab peeking

`ui.menu.window.tabs.peek`. Plastic uses one window per project. The
macOS window switcher and Mission Control let users look at another
project, so Plastic does not add an inactive-tab preview.

### Caption translation stays with the Chat agent

`ui.panel.captions.translate`. The reference editor translates captions through a
hosted service. The owner excludes hosted features. Users can ask
their own Chat agent to translate a transcript.

## Local builds for two hosted-looking rows (2026-11-24, user decision)

- `ui.panel.media.insights`: build local visual insights. On-device
  scene detection plus Apple Vision labels (objects and scenes, and
  optionally faces and text) are shown in the media panel and are
  searchable alongside speech search. Everything runs locally, with no
  network. Build batch MI1.
- `ui.recipes.preview-video`: render each recipe's starter project
  locally into a short preview clip, and play and seek it in the recipe
  view. Recipes stay private and are never published. Build batch RP1.

Both batches run before the final verification run.

## Exports use the hardware encoder (2026-11-24, user decision)

Video exports keep the hardware VideoToolbox encoder. plastic does not
add a software x264 quality mode. Code-graphics export speed comes from
exact methods only: adaptive Chromium worker counts, skipping frames
that are proven identical, and overlapping capture with encoding. Lossy
frame capture (JPEG) and GPU raster, which changed pixels, are not used.

## Build first, verify once (2026-11-23, user decision)

The remaining non-critical rows (about 140 after `0dfa016`) are closed in two phases instead of per-PR review and proof.

1. **Build phase.** Parallel batches (6–8 jobs, at most 3 concurrent cargo builds, merge checks first) build every open or partial row's missing behaviour with tests. A batch merges when its build, its own tests, the dependent crates' tests and workspace Clippy pass. No per-PR Codex review, no per-row GUI proofs, and no ledger status changes in this phase; batches may add verifiers and update notes.
2. **Verification phase**, once everything is built:
   - one consolidated Codex review of the combined diff since `0dfa016`, split by area into turns (UI, CLI/MCP, docs, render/data-safety), fixing what it finds with tests;
   - then one fresh full parity run at normal priority, with all GUI proofs in a single idle window;
   - promotions come only from that run; then republish.

Unchanged: the workflow-critical rows stay strict (the in-flight library PRs and PR #114 finish their reviews and merge as planned). Rows that can only be proven by taking the user's screen (for example native window minimize) use the request-level rule, like fullscreen and Finder reveal.

## Publish from the merged ledger (2026-11-22, user decision)

The parity block in `parity/STATUS.md` and `docs/parity.svg` come from the ledger statuses on
main, not from a fresh run. Proof-backed statuses come from each PR's
verifier run and review; `excluded` and `deliberate` record user decisions.
After every merge, run
`parity/tools/publish-ledger.sh <last-full-refresh-commit>`. Use the merge
commit from the latest reviewed nightly proof, or the last full-refresh commit
if nightly proof has not started. The publisher does not infer this commit.
It runs `plastic parity --from-ledger` without verifiers
and pushes only status file and SVG changes. It uses a clean, detached linked
worktree and builds offline. The block ends with "Statuses from per-PR proofs;
last full re-run: <date> (<sha>)".

- A full fresh re-run happens once per night. It can demote rows; demotions
  land in the ledger like any other change and then publish.
- `PLASTIC_PARITY_VERIFIER_TIMEOUT_SECS` (1 to 7200, default 300) sets the
  per-verifier timeout for a run on a loaded machine. An invalid value stops
  a verifier run. `--from-ledger` and `--from-report` ignore this setting.

## Refresh the status heatmap

Use the merged-ledger publisher above for the real status file and SVG. To
inspect a live report, pass `--readme` and `--svg` paths in scratch.
To render a saved report, use `--from-report <report.json>`. This option
still requires a complete unfiltered report whose ledger, receipts, and
proof inputs match the checkout. It does not run verifiers.

Keep the two parity markers on separate lines outside code fences.
If both markers are absent, parity inserts a new block. If the markers are
malformed, parity stops without writing the status file or SVG. If you pass
`--svg`, the status file links to that file. Otherwise, it links to `docs/parity.svg`.

## Verify and refresh one row at a time (2026-11-22, user decision)

A verifier receipt belongs to the verifier and its inputs. Reuse it only
if it passed and its command, ledger bindings, and input key still
match. A stale, missing, skipped, failed, or timed-out proof marks the
row partial and needs re-proof in the ledger report. If a key changes
during the run, retry that verifier once. If it changes again, mark the
row partial. Other rows retain their results.

- Cargo uses metadata to find the test target and its local path
  dependencies. It hashes source, manifests, features, build scripts,
  generated files, embedded assets, and the target's runtime inputs.
  A cache lookup does not build any test binary. Custom Cargo build
  configurations run fresh when parity cannot bind their inputs.
  Add runtime fixture paths to `cargo_fixtures` when a target reads new
  inputs outside its package.
- Node binds the suite, its local imports and re-exports, package
  boundaries, local URL fixtures, and the exact-test helper.
  Renderer and library proofs also bind their
  declared runtime files and tools. If a dependency cannot be resolved
  safely, run the verifier fresh and do not save a reusable receipt.
- GUI binds the step files, shared harness, renderer, and step
  fixtures. It also binds the release CLI and editor bytes. Both
  binaries are frozen for execution. The editor must still match its
  source build fingerprint. Rebuild the release editor and CLI before
  GUI proof. Build the CLI last, in a separate Cargo invocation.
- The local, checksummed version 5 store is `parity/.receipts/gui.json`.
  Older stores are not reused. Incremental runs save new passes,
  including filtered runs. An unfiltered `--full` run clears the
  previous store before it runs and writes new receipts after writing
  its reports. Reports show `ran`, `carried`, or `not-run` for each
  verifier. Carried passes keep their original source ID and date.

### Nightly full proof

Reserve an idle slot on the Mac. Use a dedicated linked worktree with the
local fixtures that the proof needs. The refresh holds an exclusive slot
in that worktree. Do not run it from `main`. Make sure that Git, `gh`,
and the toolchain work from the scheduled account.

Run `parity/tools/nightly-parity.sh` from that worktree. It fetches
`origin/main`, builds the editor and CLI, and runs `--full` at normal
priority. It uses one job because the library verifiers share a lock.
Set `PLASTIC_PARITY_VERIFIER_TIMEOUT_SECS` for the reserved slot. The
value is a per-verifier budget in seconds. With an explicit budget,
parity runs Cargo tests one by one. The script prints the scratch
directory with the full report and kept proof output.

The nightly job commits per-row results to `parity/nightly-last.json`
and demotes verified claims that need re-proof to partial. It does not
promote open or partial claims. It pushes its proof branch and opens a
PR against main. After review and merge, pass the merge commit to
`publish-ledger.sh` as the last full proof. The nightly job does not
publish the status file or SVG.

To schedule the job, create a user LaunchAgent with the following keys.
Replace the worktree path before installing it. Use a time reserved for
proof. Do not set `LowPriorityIO` or wrap the job in `nice`.

```xml
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0">
<dict>
  <key>Label</key><string>com.plastic.parity-nightly</string>
  <key>ProgramArguments</key>
  <array>
    <string>/bin/zsh</string>
    <string>/absolute/nightly-worktree/parity/tools/nightly-parity.sh</string>
  </array>
  <key>StartCalendarInterval</key>
  <dict><key>Hour</key><integer>3</integer><key>Minute</key><integer>0</integer></dict>
  <key>EnvironmentVariables</key>
  <dict><key>PLASTIC_PARITY_VERIFIER_TIMEOUT_SECS</key><string>1800</string></dict>
</dict>
</plist>
```

Save the plist in `~/Library/LaunchAgents/`. Use `plutil -lint` before
you load it with `launchctl bootstrap gui/$(id -u) <plist>`. For a
manual incremental report, run `parity/tools/refresh-parity.sh` in the
linked worktree. It also uses one job. It does not commit or publish.

## Library imports: authored joins

Library import parity preserves the saved reference editor edit. The proof
compares each clip with the saved timeline and does not repair the cut.
A mid-speech join is advisory only if the timeline cut and both source
endpoints match the saved clip within one frame. The receipt records the
timeline and source times. `plastic verify` still reports the warning.
The user can choose to run `plastic verify --fix-joins`.

An added or missing cut, a cut that moves by more than one frame, or a
frame count, duration, or range mismatch fails the proof. This decision
does not change join safety for `jumpcut`, `remove_words`, or any
Plastic-made edit.

The range verifier does not replace the full export receipt. Retain the
CLI hash, decoded probe, and MP4 hash for a passing full run. A receipt
from before relevant importer, join-scan, or render changes does not
promote a row on main. Empty projects remain import-only under the
third-round user decision above.

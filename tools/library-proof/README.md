# The reference editor library proof

The full run makes a same-name clone of each bundle under
`.local/proofs/library/`. It saves the import, command logs, and frame sheets
there. The source bundles and reference videos are read-only inputs. The
runner refuses a symlinked `.local` directory.

Run from a private worktree on macOS with `ffmpeg`, `ffprobe`, Node, and the
code-render dependencies. A release build in `target/release/plastic` is the
default. Set `PLASTIC_LIBRARY_PROOF_BIN` to select a different binary. Set
`PLASTIC_CHROME` to select a different headless Chromium binary.

    npm --prefix tools/code-render ci --no-audit --no-fund
    export PATH="/opt/homebrew/opt/rustup/bin:$PATH"
    taskpolicy -b nice -n 10 cargo build --release -j 6 --locked -p plastic-cli
    df -g /System/Volumes/Data
    PLASTIC_DRAW_CHECK_MAX_SECS=90 node tools/library-proof/run.mjs untitled-project

Pass a project slug to run only that project. Each retry has a new log
directory. Pass `--report-only` to rebuild the report from saved results.
The full run uses the live inventory and stops if it differs from the
manifest. The account and reference directories can be overridden with
`PLASTIC_LIBRARY_ACCOUNTS` and `PLASTIC_LIBRARY_REFERENCES`.

Run one slug at a time, in order of saved duration. Wait for at least
33 GiB free before you start each project. The runner checks input idle time
before each project and export. If it sees activity within 60 seconds, it
waits for 600 seconds of idle time. It stops commands if free space drops
below 28 GiB. Set `PLASTIC_LIBRARY_START_FREE_GIB` or
`PLASTIC_LIBRARY_STOP_FREE_GIB` to change either limit. Both values must be
finite positive numbers. Each command uses a private home and temporary directory.
Most commands time out after 30 minutes. Imports can take up to two
hours with draw retries. Full renders can take up to 24 hours if
multiple graphics layers need a prepass. A Chromium page-open timeout
allows one full-render retry within that time limit if the start floor
is met again. The retry keeps the completed graphics frames and the
first attempt's log.

The runner checks the range and full render against the reference editor's
frame count rule: round the range duration times the frame rate up.
This rule is in the reference editor's `ExportDialog-Cn_ZbHBV.js` at byte
96642. The installed app does not run during the proof.
The probes record the decoded frame count, canvas, and MP4 duration.
Completed range and full exports retain the decoded probe and MP4 SHA-256
before the temporary MP4 is deleted, even if validation fails. An aborted
render cleans up its staging without recording a passing receipt. The full
result records the CLI SHA-256, disk space at export start, and the lowest
free space sampled. The runner hashes each original bundle
before the clone and after the run. The hash covers paths, file contents,
and symbolic link targets. It does not follow symbolic links. Before
import, the runner hashes the private clone and compares it with the
original. If either comparison fails, the run fails. Plastic also runs
`verify-originals` on the imported project. A decode error fails the
probe even when `ffprobe` exits with status 0.

The runner saves its result and then deletes the full MP4 and frame
caches. It saves the cleanup receipt after deletion. The range MP4 is
temporary too. Compare contact sheets for visual reference, not pixel
identity. The reference files can use different export settings.

For the library-B runs, set `PLASTIC_LIBRARY_START_FREE_GIB=60` and
`PLASTIC_LIBRARY_STOP_FREE_GIB=40`. If the runner stops at the lower
limit, wait for 60 GiB free before retrying.

On macOS, set `PLASTIC_LIBRARY_FULL_PROBE=videotoolbox` to use hardware
decoding for the full MP4's video frame count. The runner keeps the
original `ffprobe` metadata and the decoder progress log. The decoder
must finish with no errors, dropped frames, or duplicate frames.
The 10-second range and exact ledger tests still use `ffprobe -count_frames`.

The runner renders the imported timeline without repair or edits. It
matches each audio and video clip to the saved bundle by item, track,
and source. Its timeline and source cuts must match within one frame.
The receipt records each matching mid-speech warning as an advisory.
Added, missing, or moved cuts and join scan errors fail the run.

For a bundle without a saved timeline, the runner checks the canvas and
media list against the bundle and requires `verify` to pass with only
the empty-timeline warning. It does not render those projects.

## Historical receipts from PR #35

The original worker's proof directory contains these full runs:

| Row | Receipt | Limit |
| --- | --- | --- |
| Best Moments Vertical Reels | `best-moments-vertical-reels/run-TeM5zI` | Pre-main build; 12,581 decoded frames. |
| Cancelling My OpenAI Plan — Reels | `cancelling-my-openai-plan-reels/run-pAZg43` | Earlier retry build; 20,560 decoded frames of an edited and repaired timeline. |
| The Reviewer Gets Reviewed — Reels | `the-reviewer-gets-reviewed-reels/run-Jf3BKQ` | Isolated `6a7f926` build; 18,395 decoded frames. |

The historical builds predate main's import, join-scan, and render
changes. They have probes and cleanup receipts but no MP4 hash.
These runs did not qualify the three rows for promotion. The current
receipts below cover the unedited imports.

## Deterministic-raster library-B re-proof

PR #122 changed code graphics to use CPU rasterization and updated the
My Agents Have Agents baseline. The earlier receipts below predate that
change. This pass uses the proof runner from #93 and #95 with a release
build that includes #122.

Run one project at a time: Make 7 Vertical Reels, Best Moments Vertical
Reels, Cancelling My OpenAI Plan Reels, The Reviewer Gets Reviewed Reels,
and My Agents Have Agents. Keep a row open or partial until its fresh full
export and every exact verifier pass. Compare the original bundle hash
before and after the full proof and after the exact verifier.

The release source was `50f576dc88cf81cfe53343f7ceb53b8c080897df`.
The release CLI SHA-256 was `36a924b09294e72bf24a3f76779a0c69ee914b648049a2a321942b017ddad5ce`.
The proof and exact verifiers ran at nice 0 with Chromium revision 1255.
Each full export passed an independent VideoToolbox decode. The exact
range verifiers used `ffprobe -count_frames`.

The parity command stopped during schema validation because an unrelated
editor-surface verifier lacked a `kind`. The proof driver ran each named
Node test and each named Rust release contract directly.

### Make 7 Vertical Reels

The full import took 24.90 s. Exact imports took 18.93 s.
The full MP4 decoded 10,228 frames at 1080×1920 at 30 fps in 340.933333 s.
Video lasted 340.933333 s. Audio lasted 340.933333 s.
The MP4 SHA-256 was `c6fa066f8f71d8e07dac6521ae2139ccadf5a5d80d7215714dbc9bcbdcf5bcf7`.
The original bundle SHA-256 was `0ec96b17e444966f9e8ea762a88753b12602cdde60fee3967212850fe934b51d`.
It matched the private clone and stayed unchanged through the full proof
and the exact verifier.

The exact verifier ran fresh and passed.
The ledger row is `verified`.
Free space was 90.28 GiB at export start and reached a sampled low of 81.60 GiB.
The full MP4, frame caches, and private clone were removed.
See the [decoded probe and exact verifier receipt](receipts/deterministic-raster/make-7-vertical-reels-9.json).

### Best Moments Vertical Reels

The full import took 0.10 s. Exact imports took 0.12 / 0.11 s.
The full MP4 decoded 12,581 frames at 1080×1920 at 60 fps in 209.683333 s.
Video lasted 209.683333 s. Audio lasted 209.683333 s.
The MP4 SHA-256 was `2c2b591ba2e7a531ed056dae6411c4fdbf21eddfe9252ef872496eb69a0bffcd`.
The original bundle SHA-256 was `411b01bd866cf25d716ac1dbd9dd5ece0a2a4424ff05cb7a9098a9d1734a377f`.
It matched the private clone and stayed unchanged through the full proof
and the exact verifier.

All 4 exact verifiers ran fresh and passed, including the ten-sample camera crop.
The ledger row is `verified`.
Free space was 146.00 GiB at export start and reached a sampled low of 144.38 GiB.
The full MP4, frame caches, and private clone were removed.
See the [decoded probe and exact verifier receipt](receipts/deterministic-raster/best-moments-vertical-reels.json).

### Cancelling My OpenAI Plan Reels

The full import took 15.23 s. Exact imports took 11.41 s.
The full MP4 decoded 20,563 frames at 1080×1920 at 60 fps in 342.716667 s.
Video lasted 342.716667 s. Audio lasted 342.716667 s.
The MP4 SHA-256 was `7dc16fe81210b4d0e7ce17ac689dc8a55cd06ff7447a393e2e17e5d8bba07427`.
The original bundle SHA-256 was `6612ba169a4471f34db088f405393591f64842d673d23eecec0344cb04b692db`.
It matched the private clone and stayed unchanged through the full proof
and the exact verifier.

The exact verifier ran fresh and passed.
The ledger row is `verified`.
Free space was 144.54 GiB at export start and reached a sampled low of 136.05 GiB.
The full MP4, frame caches, and private clone were removed.
See the [decoded probe and exact verifier receipt](receipts/deterministic-raster/cancelling-my-openai-plan-reels.json).

### The Reviewer Gets Reviewed Reels

The full import took 13.13 s. Exact imports took 13.44 s.
The full MP4 decoded 18,395 frames at 1080×1920 at 60 fps in 306.583333 s.
Video lasted 306.583333 s. Audio lasted 306.583333 s.
The MP4 SHA-256 was `cb1f7d606a02405da3131d094ed6e6b8c51b142e4c1eba427d3340c0b66caed9`.
The original bundle SHA-256 was `d262dcdc016e9d406a08f592e5296ca5a50b1487199caaa55a5c24a7c1ee907f`.
It matched the private clone and stayed unchanged through the full proof
and the exact verifier.

The exact verifier ran fresh and passed.
The ledger row is `verified`.
Free space was 141.28 GiB at export start and reached a sampled low of 141.18 GiB.
The full MP4, frame caches, and private clone were removed.
See the [decoded probe and exact verifier receipt](receipts/deterministic-raster/the-reviewer-gets-reviewed-reels.json).

### My Agents Have Agents

The full import took 41.15 s. Exact imports took 20.80 s.
The full MP4 decoded 153,050 frames at 1920×1080 at 60 fps in 2550.833333 s.
Video lasted 2550.833333 s. Audio lasted 2550.833333 s.
The MP4 SHA-256 was `bc32f420948a39d6669dbe4e51ad89f6e998bb2f7757c076cc0293667a91dc87`.
The original bundle SHA-256 was `b60e22e49e32f29ab2d79cc05233116d1a67a36e6e10ae604bf406cd863fa4d5`.
It matched the private clone and stayed unchanged through the full proof
and the exact verifier.

The exact verifier ran fresh and passed.
The ledger row is `verified`.
Free space was 152.09 GiB at export start and reached a sampled low of 130.89 GiB.
The full MP4, frame caches, and private clone were removed.
See the [decoded probe and exact verifier receipt](receipts/deterministic-raster/my-agents-have-agents.json).

## Historical library-B proofs (after `bb164ae`, before #122)

The release build includes `bb164ae`. Its source commit was `d5e54f0418e04f19737753d00fd82253fb758586`.
The release CLI SHA-256 was `d601516974bba819ee3fe9fdb42eb66311a9fd20e6fd5e01ec288c60002b5f4d`.
The proof and exact commands ran at normal macOS priority.

The original bundle SHA-256 was the same before the full proof, after
the full proof, and after the exact verifier for each project:

| Project | Original bundle SHA-256 |
| --- | --- |
| Make 7 Vertical Reels | `0ec96b17e444966f9e8ea762a88753b12602cdde60fee3967212850fe934b51d` |
| Best Moments Vertical Reels | `411b01bd866cf25d716ac1dbd9dd5ece0a2a4424ff05cb7a9098a9d1734a377f` |
| Cancelling My OpenAI Plan Reels | `6612ba169a4471f34db088f405393591f64842d673d23eecec0344cb04b692db` |
| The Reviewer Gets Reviewed Reels | `d262dcdc016e9d406a08f592e5296ca5a50b1487199caaa55a5c24a7c1ee907f` |
| My Agents Have Agents | `b60e22e49e32f29ab2d79cc05233116d1a67a36e6e10ae604bf406cd863fa4d5` |

### Make 7 Vertical Reels

The full import took 22.65 s. The exact verifier import took 20.42 s.
Every sampled one-minute load was below 18 during the exact import.
All 331 saved cuts matched and kept 22 authored join advisories.
The proof range decoded 300 frames in 10.000000 seconds.
The full MP4 decoded 10,228 frames at 1080×1920 and 30 fps in 340.933333 seconds.
Its video and audio lasted 340.933333 and 340.933333 seconds.
Its SHA-256 was `4ff1bd8b1c6abe57b4210e7ec3fba078759156200049d07b37b0a60011422a01`.
The full render took 1548.26 seconds.
The MP4 hash differs from the historical library-B export. See the hash comparison below.
Eight of the ten saved Plastic samples match byte for byte. The two
others scored 0.999103 and 0.999351 on structural similarity (1 is an exact
pixel match). These sampled frames do not prove full-export equivalence.

The exact Node verifier ran fresh and passed.
The ledger row is `verified`.
The lowest sampled full-proof free space was 112.05 GiB.
The original bundle hash matched before and after the full proof and after the exact verifier.
The runner saved the probe and hash before it removed the full MP4 and frame cache.
The proof driver removed the private clone.

Local receipts under `.local/proofs/library/`:

- `make-7-vertical-reels-9/run-ZorT9L/`: full proof, probe, and cleanup receipts.
- `library-b-bb164ae.LzgVRC/make-7-vertical-reels-9.YAHXUv/exact.YfEsQ0/`: exact verifier results.
- `library-b-bb164ae.LzgVRC/make-7-vertical-reels-9.YAHXUv/imports.jsonl`: import timings and host load.

### Best Moments Vertical Reels

The full import took 0.06 s. The exact verifier imports took 0.05 s and 0.07 s.
All 153 saved cuts matched and kept 79 authored join advisories.
The proof range decoded 600 frames in 10.000000 seconds.
The full MP4 decoded 12,581 frames at 1080×1920 and 60 fps in 209.683333 seconds.
Its video and audio lasted 209.683333 and 209.683333 seconds.
Its SHA-256 was `c3c8b37aa9e7dd4f0b426ed405efb10237df700ca0d5e169859e9feae5c54090`.
The full render took 103.85 seconds.
The MP4 hash differs from the historical library-B export. See the hash comparison below.

All four exact verifiers ran fresh and passed, including the ten-sample camera crop.
The ledger row is `verified`.
The lowest sampled full-proof free space was 116.67 GiB.
The original bundle hash matched before and after the full proof and after the exact verifier.
The runner saved the probe and hash before it removed the full MP4 and frame cache.
The proof driver removed the private clone.

Local receipts under `.local/proofs/library/`:

- `best-moments-vertical-reels/run-3U8eB8/`: full proof, probe, and cleanup receipts.
- `library-b-bb164ae.LzgVRC/best-moments-vertical-reels.6vhzyR/exact.SB6fx5/`: exact verifier results.
- `library-b-bb164ae.LzgVRC/best-moments-vertical-reels.6vhzyR/imports.jsonl`: import timings and host load.

### Cancelling My OpenAI Plan Reels

The full import took 6.32 s. The exact verifier imports took 6.98 s.
All 172 saved cuts matched and kept 0 authored join advisories.
The proof range decoded 600 frames in 10.000000 seconds.
The full MP4 decoded 20,563 frames at 1080×1920 and 60 fps in 342.716667 seconds.
Its video and audio lasted 342.716667 and 342.716667 seconds.
Its SHA-256 was `dc3f54e9e828696dd9d78f02f6d460ee6a4412b5449a14474596f7a989ee1dc2`.
The full render took 163.80 seconds.
The MP4 hash differs from the historical library-B export. See the hash comparison below.
10 of 10 retained Plastic samples match byte for byte.
The samples do not prove full-export equivalence.

The exact Node verifier ran fresh and passed.
The ledger row is `verified`.
The lowest sampled full-proof free space was 114.65 GiB.
The original bundle hash matched before and after the full proof and after the exact verifier.
The runner saved the probe and hash before it removed the full MP4 and frame cache.
The proof driver removed the private clone.

Local receipts under `.local/proofs/library/`:

- `cancelling-my-openai-plan-reels/run-Qhh0k3/`: full proof, probe, and cleanup receipts.
- `library-b-bb164ae.LzgVRC/cancelling-my-openai-plan-reels.iWZJFo/exact.2vpRQV/`: exact verifier results.
- `library-b-bb164ae.LzgVRC/cancelling-my-openai-plan-reels.iWZJFo/imports.jsonl`: import timings and host load.

### The Reviewer Gets Reviewed Reels

The full import took 7.33 s. The exact verifier imports took 7.59 s.
All 274 saved cuts matched and kept 17 authored join advisories.
The proof range decoded 600 frames in 10.000000 seconds.
The full MP4 decoded 18,395 frames at 1080×1920 and 60 fps in 306.583333 seconds.
Its video and audio lasted 306.583333 and 306.583333 seconds.
Its SHA-256 was `1d7150e0aab213f1384f0da5c7d3186041231150884e8c649b397e85090c36bb`.
The full render took 204.42 seconds.

The exact Node verifier ran fresh and passed.
The ledger row is `verified`.
The lowest sampled full-proof free space was 113.62 GiB.
The original bundle hash matched before and after the full proof and after the exact verifier.
The runner saved the probe and hash before it removed the full MP4 and frame cache.
The proof driver removed the private clone.

Local receipts under `.local/proofs/library/`:

- `the-reviewer-gets-reviewed-reels/run-GcJ2UU/`: full proof, probe, and cleanup receipts.
- `library-b-bb164ae.LzgVRC/the-reviewer-gets-reviewed-reels.Qd47mp/exact.KtVV9G/`: exact verifier results.
- `library-b-bb164ae.LzgVRC/the-reviewer-gets-reviewed-reels.Qd47mp/imports.jsonl`: import timings and host load.

### My Agents Have Agents

The full import took 48.79 s. The exact verifier imports took 18.92 s.
All 3,319 saved cuts matched and kept 177 authored join advisories.
The proof range decoded 600 frames in 10.000000 seconds.
The full MP4 decoded 153,050 frames at 1920×1080 and 60 fps in 2550.833333 seconds.
Its video and audio lasted 2550.833333 and 2550.833333 seconds.
Its SHA-256 was `e0d739f04f6f2e53e8bccc27b699e1ff3ed040ccc6e0c506c148e609bb8516bc`.
The full render took 2326.08 seconds.
The MP4 hash differs from the historical library-B export. See the hash comparison below.
10 of 10 retained Plastic samples match byte for byte.
The samples do not prove full-export equivalence.

The exact Node verifier ran fresh and passed.
The ledger row is `verified`.
The lowest sampled full-proof free space was 113.76 GiB.
The original bundle hash matched before and after the full proof and after the exact verifier.
The runner saved the probe and hash before it removed the full MP4 and frame cache.
The proof driver removed the private clone.

Local receipts under `.local/proofs/library/`:

- `my-agents-have-agents/run-g8BZWe/`: full proof, probe, and cleanup receipts.
- `library-b-bb164ae.LzgVRC/my-agents-have-agents.dYAxNy/exact.2SxUiS/`: exact verifier results.
- `library-b-bb164ae.LzgVRC/my-agents-have-agents.dYAxNy/imports.jsonl`: import timings and host load.

## Historical and fresh MP4 hashes

The four historical and fresh pairs used byte-identical imported project
files, the same frame rates, and the same `h264_videotoolbox` encoder.
Their frame counts, durations, and join counts agree. The encoder
configuration and join-scan code did not change. PR #103 added review
proxies, but `render` does not enable them.

PR #113 reported matching decoded frames for its 60-second test and a
matching file hash for a separate ProRes test. The ProRes result does not
establish byte identity for these H.264 MP4s.

The encoder can change MP4 bytes with no code or pixel change. In a
two-run control of the same test pattern, the MP4 files differed by two
bytes in an H.264 SEI message (encoder metadata). The decoded video and
audio hashes matched. The compressed video hashes matched after the
comparison removed the SEI messages.

Two exports of Best Moments on the same build reproduced the same kind
of change. The 1–11 second files differed by one byte. All 600 decoded
frames, the decoded audio, and the H.264 packets without SEI matched.

For the PR #113 comparison, build `ab8e358` and reverse only the `bb164ae`
changes to `crates/plastic-render/src/export.rs` and `tools/code-render/lint.mjs`
in a scratch worktree. Import the same private bundle clone on both sides.
Use a fresh code cache for each export and Chromium headless shell
revision 1255. Render the saved canvas with `render --from 1 --to 11`.
Compare the decoded frames, audio, and compressed stream hashes:

    node tools/library-proof/compare-ranges.mjs main.mp4 reverted.mp4

| Best Moments 1–11 s | MP4 SHA-256 |
| --- | --- |
| `ab8e358` | `3d39af374887a7424c38a8d4f752295ac478b12ad4d6ae252b2337f00033d402` |
| `ab8e358`, repeat | `2f36fefec7e39e25abe847b2fa8c1ec52761e342e2a4368a2e53fe9e883cda95` |
| `ab8e358` with PR #113 changes reversed | `8576416de01a7cbe5063ec34e44a47c13d1a7bbd3dcb1597b272c46af63a9148` |

The A/B files both decoded 600 frames at 1080×1920 and 60 fps over
10 seconds. Every frame and its presentation time matched. The decoded
audio and compressed video without SEI matched too. Only three bytes in
the first H.264 user-data SEI message differed. Best Moments contains no
code graphics, so this range does not exercise reuse.

The original full MP4s were deleted after probing, so their exact byte
differences cannot be recovered from the receipts. Best Moments and
Cancelling kept the same file sizes. Make 7 and My Agents were 12,476
and 52,903 bytes smaller, respectively; equal-length SEI changes like
those above cannot account for that.
The two changed Make 7 thumbnails differed by at most 5 and 6 levels
per 8-bit color channel. They are not full-resolution frame evidence.

## Historical library-B receipts (before `bb164ae`)

The following receipts predate static code-graphics reuse and do not qualify
these rows for promotion on a build that includes `bb164ae`.

### My Agents Have Agents

On 2026-11-22, the private clone imported with no warnings or unsupported
items. All 3,319 audio and video cuts matched the saved timeline. The full
export kept 177 authored mid-speech warnings with no join scan errors.
The 1–11 second range decoded to 600 frames at 1920 × 1080 and 60 fps.
It lasted 10.000000 seconds and kept one authored warning.

The full MP4 decoded to 153,050 frames at 1920 × 1080 and 60 fps. The audio,
video, and container each lasted 2,550.833333 seconds. The reference editor
reference container had the same duration. The 2,591,684,851-byte MP4 had
SHA-256 `863086b7e43ee3a3b7e8e764ec9f524aaa600f85cf9efc9bf387945bdf60e321`.

The first decode probe reached its 30-minute deadline. A second probe
decoded the same MP4 after its SHA-256 matched the first receipt. It saved
the ten frame pairs and found no changes in 18 original media files.
The source bundle hash matched before and after the run and after recovery:
`b60e22e49e32f29ab2d79cc05233116d1a67a36e6e10ae604bf406cd863fa4d5`.
The runner removed its MP4 path and frame cache. The recovery step removed
the last MP4 link after it recorded the successful probe and originals check.

Free space was 116.42 GiB at export start. The lowest sampled free space
was 116.15 GiB during the full proof and 128.14 GiB during recovery.
The exact verifier `node:tools/library-proof/workflows.test.mjs::my-agents-have-agents`
ran fresh and passed.

Local receipts are under `.local/proofs/library/`. The first attempt is
`my-agents-have-agents/run-5LER6a/result.json`. The successful probe, contact
sheet, and cleanup log are in `library-b.g0K39f/my-agents-have-agents.gNA9kS/probe-fallback.R6PLFe/`.
The exact verifier report is in the `exact.QOLlSp/` directory next to it.

### Make 7 Vertical Reels

The 2026-11-23 library-B proof matched all 331 saved audio and video cuts.
The 1–11 second range decoded 300 frames in 10.000000 seconds and kept
one authored join advisory. The full export kept 22 with no scan errors.

The full MP4 decoded 10,228 frames at 1080 × 1920 and 30 fps. Audio,
video, and container each lasted 340.933333 seconds. The reference editor
reference container lasted 340.926667 seconds. The 809,331,790-byte MP4
had SHA-256 `42a175f792f3d3be3b9d2019d7ff2f938462d2c64db1f549851eba26321fa2d7`.

The first render stopped with `Error: page.setContent: Timeout 30000ms exceeded.`
The built-in retry reused the saved graphics frames and finished in
10,617.01 seconds. All 16 media fingerprints matched. The bundle SHA-256
matched before and after the proof and after the exact rerun:
`0ec96b17e444966f9e8ea762a88753b12602cdde60fee3967212850fe934b51d`.
The runner removed the MP4 and frame cache after saving the probe and
the ten frame pairs. Free space was 131.01 GiB at export start and reached
a sampled low of 113.78 GiB.

At that point the row remained open. The parity run returned `No matching test reported a pass`.
The direct rerun of `node:tools/library-proof/workflows.test.mjs::make-7-vertical-reels-9`
failed with `Import: command timed out` at the 270-second deadline.

Local receipts under `.local/proofs/library/`:

- `make-7-vertical-reels-9/run-DWbyRk/`: full proof, contact sheet, and cleanup.
- `library-b-reels.VOo5DV/make-7-vertical-reels-9.6A6DsT/exact.rJAOr1/`: parity report.
- `library-b-reels.VOo5DV/make-7-vertical-reels-9.6A6DsT/exact-direct.8SDmXx/`: named test output.

### Best Moments Vertical Reels

The 2026-11-23 library-B proof matched all 153 saved audio and video cuts.
The 1–11 second range decoded 600 frames in 10.000000 seconds and kept
three authored join advisories. The full export kept 79 with no scan errors.

The full MP4 decoded 12,581 frames at 1080 × 1920 and 60 fps. Audio,
video, and container each lasted 209.683333 seconds. The reference editor
reference container lasted 209.770667 seconds. The 516,276,636-byte MP4
had SHA-256 `6f4e644b9157a72e097140ff90c9486144456bc96e0f79d4396349ebe2d729d2`.

All five original media fingerprints matched. The bundle SHA-256 matched
before and after the proof and after the exact rerun:
`411b01bd866cf25d716ac1dbd9dd5ece0a2a4424ff05cb7a9098a9d1734a377f`.
The runner removed the MP4 and frame cache after saving the probe and
the ten frame pairs. Free space was 116.40 GiB at export start and reached
a sampled low of 114.02 GiB.

The first exact run passed the crop test, but reported no range test pass.
Both Cargo verifiers hit their deadlines during the cold build. After a
separate release build of the test binary, all four exact verifiers ran
fresh and passed. The crop test checks a minimum luma SSIM of 0.95, an
image similarity score, at ten times. It does not certify captions or
source frames.

Local receipts under `.local/proofs/library/`:

- `best-moments-vertical-reels/run-DLe8Td/`: full proof, contact sheet, and cleanup.
- `library-b-reels.VOo5DV/best-moments-vertical-reels.OPSMmL/exact.3RAsgY/`: first parity report.
- `library-b-reels.VOo5DV/best-moments-vertical-reels.OPSMmL/exact-prebuilt.BZsMZq/`: passing parity report.

### Cancelling My OpenAI Plan Reels

The 2026-11-23 library-B proof matched all 172 saved audio and video cuts.
The 1–11 second range decoded 600 frames in 10.000000 seconds. The range
and full export had no join advisories or scan errors.

The full MP4 decoded 20,563 frames at 1080 × 1920 and 60 fps. Audio,
video, and container each lasted 342.716667 seconds. The reference editor
reference container lasted 342.740000 seconds. The 614,384,739-byte MP4
had SHA-256 `3bd2c2230e52fe8d45ba72d6ac5e323518e8ed63adf1de23f403fa992235715d`.
This proof used the saved edit. The earlier 20,560-frame receipt came from
an edited copy.

The render took 4,434.33 seconds. All five original media fingerprints
matched. The bundle SHA-256 matched before and after the proof and after
the exact rerun:
`6612ba169a4471f34db088f405393591f64842d673d23eecec0344cb04b692db`.
The runner removed the MP4 and frame cache after saving the probe and
the ten frame pairs. Free space was 118.77 GiB at export start and reached
a sampled low of 114.51 GiB.

At that point the row remained open. The parity run returned `No matching test reported a pass`.
The direct rerun of the named workflow test failed with
`Range render: command timed out` at the 270-second deadline.

Local receipts under `.local/proofs/library/`:

- `cancelling-my-openai-plan-reels/run-x5xPFo/`: full proof, contact sheet, and cleanup.
- `library-b-reels.VOo5DV/cancelling-my-openai-plan-reels.LIACky/exact.QwRKqL/`: parity report.
- `library-b-reels.VOo5DV/cancelling-my-openai-plan-reels.LIACky/exact-direct.1RA7uT/`: named test output.

## Historical library-C receipts before PR #113

The library-C worktree built the release CLI from source at
`2b5ed0e2fab93744e83119c9cb311dddc1f8cf05`. The SHA-256 of
`target/release/plastic` was
`ee2ec06177671f3214a985f11139e904a31624a6f168a95b5cddba6c277a5263`.
The full runner and the exact ledger verifiers used that binary. These results
predate the renderer change in PR #113 and cannot promote a row on main.

The start floor was 60 GiB. The stop floor was 40 GiB. The free-space
figures below are the lowest samples from the shared volume during each
full run. Each receipt keeps the decoded probe and MP4 hash after cleanup.

| Project | Full frames | Saved / MP4 / reference duration (s) | Exact verifier | Status on that build | Min free (GiB) |
| --- | ---: | --- | --- | --- | ---: |
| [`edit-2026-11-11-17-37-37`](receipts/edit-2026-11-11-17-37-37.json) | 74,666 | 1244.425 / 1244.433333 / 1244.480 | Passed, fresh | Verified | 121.46 |
| [`edit-2026-11-11-17-37-37-2`](receipts/edit-2026-11-11-17-37-37-2.json) | 77,219 | 1286.967 / 1286.983333 / 1287.082667 | No pass; diagnostic import timeout | Open | 121.98 |
| [`edit-a001-1116536-pm-c001`](receipts/edit-a001-1116536-pm-c001.json) | 118,868 | 1981.1333 / 1981.133333 / 1981.161333 | No pass; diagnostic source-print timeout | Open | 121.18 |

## Historical library-C receipts after PR #113

The release CLI built at `d39dc4201a30a381415e39eab116f544744d53b7`
includes `bb164ae`. The CLI SHA-256 is
`d54454034bfef79c249374341dba9e4a6494adcba024a2574da49b88c7fe64b6`.
Each receipt records the full decoded probe, MP4 SHA-256, source hashes,
and the result of the exact Node verifier named by the ledger.
Import times are CLI wall times on fresh projects at nice 0.
The exact verifier keeps its 270-second deadline. The disk minimum
comes from the full proof on the shared volume.
The full and exact proofs check saved cuts, authored joins, and decoded
frame counts and durations. They do not require equal MP4 hashes.

| Project | Import, full / exact (seconds) | Full frames | MP4 duration (seconds) | Exact verifier | Status on that build | Min free (GiB) |
| --- | ---: | ---: | ---: | --- | --- | ---: |
| [`cancelling-my-openai-plan`](receipts/bb164ae/cancelling-my-openai-plan.json) | 11.12 / 15.61 | 69143 | 1152.383333 | Passed, fresh | Verified | 114.79 |
| [`edit-2026-11-11-17-37-37-2`](receipts/bb164ae/edit-2026-11-11-17-37-37-2.json) | 51.42 / 50.05 | 77219 | 1286.983333 | Passed, fresh | Verified | 112.05 |
| [`edit-a001-1116536-pm-c001`](receipts/bb164ae/edit-a001-1116536-pm-c001.json) | 17.21 / 13.28 | 118868 | 1981.133333 | Passed, fresh | Verified | 117.53 |
| [`edit-2026-11-11-17-37-37`](receipts/bb164ae/edit-2026-11-11-17-37-37.json) | 13.75 / 13.28 | 74666 | 1244.433333 | Passed, fresh | Verified | 118.70 |

The live bundle SHA-256 in each row is the same before and after the full
proof and after the exact verifier. Both the movies and the private
The reference editor copies were removed after proof.

| Project | Full MP4 SHA-256 | Live bundle SHA-256 (before / after / after exact) |
| --- | --- | --- |
| Cancelling My OpenAI Plan | `91387f69752e72ee14cccfb2d8accdc99fc31ede0f2b573b058ad225bda37bf7` | `1bcee1b8bbde3e24986efc40f07567c0f062e5d38bdbb55acc9a1cce0e8cc611` |
| Edit 1 | `700f0203fa69e2abdeebf432c839ca7711500f17073bb1c8375ad5fd58e8028f` | `56c6bbbddd334fe8ef97b82291ace90c201c20b991fd84c2440d7ad203e7398c` |
| Edit 2 | `caac0bca562373a693dd18972265b15ac20bdab8e1119b1fc3ad0408af902d4d` | `8d1e087cbc41b870256dd0802ab7406c9883c1999a3de168dbce6ad18a52621a` |
| A001 | `6eb3fdb89e5f8506c037e6257f485237f2d8db36b9163fa6e736328b5fd81d9e` | `e4482c7acd3877291404b537058627b503906f1c23af9a3b6a2deec8872c064d` |

The three refreshed edit MP4 hashes differ from their historical hashes.
The 10-second range hashes also differ between fresh full-proof and exact
runs on the same binary. At matching timestamps, Edit 2 matched six of ten
retained decoded PNGs. A001 and Edit 1 each matched all ten. These samples
do not establish whole-export pixel identity or the cause of the differences.

### Edit 2 export determinism

Two ProRes HQ exports of seconds 1–11 used the same saved import and
CLI binary, pinned Chromium, and separate empty graphic caches. Both
outputs decoded to 600 frames at 1920×1080 and 60 fps. The original
renderer differed at 257 frames. The first difference was frame 325
(zero-based), at timeline time 6.417 s inside the animated stat card.
With only PR #113's `export.rs` and `lint.mjs` changes reverted, 222
frames differed. The mismatch predates that PR and does not require H.264.

The two runs had 257 different PNGs in their graphic caches before
encoding. In six sampled PNGs, only 2–17 pixels changed around the card's
text. RGB channels differed by at most two levels and alpha did not change.
The same browser worker produces different pixels at the same time if it
draws different earlier poses. Export workers get different frame sequences
when the cache path changes. The regression test checks that the final PNG
matches across those two frame sequences.

In the raster experiment, the export sidecar disabled Chromium GPU
rasterization. It kept SwiftShader for WebGL and did not change the
preview sidecar. Two repeats with the fix matched all 280 graphic PNGs
and all 600 decoded video frames, including timestamps. Both MOVs had SHA-256
`9a822e2e39fb14204e1aad9d2db48b8f3d8b78590612eef28191972b7a927130`.
The export cache key includes the sidecar, so it does not reuse frames
from the old raster path.

The separate mah4 15–25 s ProRes control reproduced the pinned
`e59214116c643a555b2c8d1a72c170017a4838f1043fcee882fadaa7fb9ac4a2`
with the pre-fix sidecar. The fixed sidecar produced
`686251dee216d025b83cee9af5c2ea94c23d840ea3345db2c10f427bafb4578b`.
Both decoded 600 video frames and had identical decoded audio hashes.
CPU raster changed 425 of the 426 cached graphic PNGs. The decoded
video comparison measured 54.95 dB PSNR across the range. The pinned
byte-hash check does not pass with this change. The reference is unchanged.

All four full receipts above used the prior raster path for code graphics.
Their rows keep main's status. Re-prove them on a build with the
deterministic code-graphics raster fix (P2) before promoting them.

## Deterministic-raster re-proof: library C

These proofs use the release CLI built from `50f576d`, which includes
the deterministic code-graphics raster change from PR #122. Each row
requires a full export and a fresh run of its exact ledger verifier on
that build. The older receipts above do not qualify these rows.

Release CLI SHA-256: `b69275ec6533d8a08b27b193119d9d8bf684decd4511bc8524e1b3e5b42728d4`.
The full runner and exact verifiers ran at normal priority with the
pinned Chromium headless shell, revision 1255.

### Cancelling My OpenAI Plan

The full-proof import took 12.76 s. The exact verifier import took 18.52 s.
The full MP4 decoded 69,143 frames at 1920×1080 at 60 fps in 1152.383333 seconds.
MP4 SHA-256: `1d546d9ff024c510d590c8bb15f6f75edd87501c445e1b3a3782a899b4dc983e`.
The exact Node verifier ran fresh and passed. The ledger row is `verified`.

The original bundle SHA-256 matched before proof, after the full proof, and after the exact verifier:
`1d49656eeb4ae0dfb2edfa198938659464c52be942f233546fb3c285a7c1383c`.
Free space was 92.26 GiB at export start and reached a sampled low of 81.60 GiB.
The proof removed the export staging, frame caches, and private clone.
See the [proof receipt](receipts/pr122/cancelling-my-openai-plan.json).

### Edit 2

The full-proof import took 55.61 s. The exact verifier import took 71.32 s.
The full MP4 decoded 77,219 frames at 1920×1080 at 60 fps in 1286.983333 seconds.
MP4 SHA-256: `e8acd76eebd2ace13abe3cbadb0fb5598f948558d75a0dabd356556551ad54f4`.
The exact Node verifier ran fresh and passed. The ledger row is `verified`.

The original bundle SHA-256 matched before proof, after the full proof, and after the exact verifier:
`9f51e4cbdb8e8d3d7f48d875753bff2d14bb20fa217e8bf7a3222160a8629f28`.
Free space was 107.70 GiB at export start and reached a sampled low of 103.05 GiB.
The proof removed the export staging, frame caches, and private clone.
See the [proof receipt](receipts/pr122/edit-2026-11-11-17-37-37-2.json).

### A001

The full-proof import took 23.52 s. The exact verifier import took 28.27 s.
The full MP4 decoded 118,868 frames at 1920×1080 at 60 fps in 1981.133333 seconds.
MP4 SHA-256: `9705be8b55eb07159b8ff40f4aef9c03715e4b82fee4201b6eee8856c71db471`.
The exact Node verifier ran fresh and passed. The ledger row is `verified`.

The original bundle SHA-256 matched before proof, after the full proof, and after the exact verifier:
`461005b6eb0339a85842cd8b766744d2037ebe5a92bb6f3bf7fab455a8dc18c3`.
Free space was 149.24 GiB at export start and reached a sampled low of 138.92 GiB.
The proof removed the export staging, frame caches, and private clone.
See the [proof receipt](receipts/pr122/edit-a001-1116536-pm-c001.json).

### Edit 1

The full-proof import took 23.32 s. The exact verifier import took 15.28 s.
The full MP4 decoded 74,666 frames at 1920×1080 at 60 fps in 1244.433333 seconds.
MP4 SHA-256: `4295c48937b625a8e6ff177c402ab3efefde724589c728fbd0a697f6747ef920`.
The exact Node verifier ran fresh and passed. The ledger row is `verified`.

The original bundle SHA-256 matched before proof, after the full proof, and after the exact verifier:
`a6c0102a5f77a8704c2f70faf555a21614c0b49a45d3836220c193f0523ddbfb`.
Free space was 142.54 GiB at export start and reached a sampled low of 130.90 GiB.
The proof removed the export staging, frame caches, and private clone.
See the [proof receipt](receipts/pr122/edit-2026-11-11-17-37-37.json).

## Short parity check

The ledger tests require the private same-name copies from the full run.
They do not discover or modify the live library. Each range test imports
a fresh Plastic project, runs `verify`, and renders up to ten seconds
to check the probe and range join results. The two import-only rows use
`empty-import.test.mjs` instead; they do not attempt an export.
To fit the parity deadline, the Make 7 verifier renders seconds 1–2,
which include the authored join at 1.435 seconds. The Cancelling My OpenAI
Plan verifier renders seconds 1–5. Both full proofs still check seconds 1–11
before they render the whole project.

    target/release/plastic parity --area workflows --jobs 1 --skip-kind gui --json \
      --report .local/proofs/library/parity.md

The short check exits instead of waiting at the idle gate inside the
ledger timeout. A short range is not proof of the full
export or its whole-timeline join scan.

The Best Moments crop test also requires the matching reference editor export.
It compares the static camera background at the same ten timeline times
in the unedited import and the reference. Each luma SSIM must reach 0.95.
The test does not measure caption or source-frame parity. To see the
scores, run `node --test tools/library-proof/crop.test.mjs`.

The full run and the short checks share a lock. Detached commands stop
when their runner exits. If a runner was forcibly stopped, check the PID
in `.local/proofs/library/.running`. Remove the stale lock only after you
confirm that the runner and its commands have exited.

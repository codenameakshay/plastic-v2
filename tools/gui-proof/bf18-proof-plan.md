# BF18 invisible export proof contract

Run each case in an isolated, invisible GUI session after the release editor and CLI are built. The runner must keep the editor in its own temporary `HOME` and `PLASTIC_LIBRARY`, drive it only over the private input socket, and record target-window captures plus a JSON result. Each case gets fresh synthetic media and a project copy; no user project or real media is opened.

Use these `--only` IDs:

- `bf18-preset-roundtrip`: select 1080p60, save the preset, close/reopen, and assert the persisted value is still 1080p60.
- `bf18-loudness-true-peak`: export a deliberately hot synthetic tone with loudness normalization, then use `ffmpeg -nostdin -filter_complex ebur128=peak=true` to require integrated loudness in [-14.5, -13.5] LUFS and measured true peak at or below the configured ceiling.
- `bf18-srt-edit-timing`: seed a caption, change its two boundaries and text through the patch command, then export through the UI and compare the exact SRT bytes.
- `bf18-burnt-vs-clean-pixels`: export the same caption with burn enabled and disabled. Verify the decoded clean frame stays flat during the cue on the solid-color source, then count changed pixels in the caption region of the burned export. Before the cue the two exports must agree.
- `bf18-source-refusal-reveal`: attempt to export to the current project's source media and to a delivery used as source media by another library project. Assert both refusals preserve the source bytes. Prove Reveal targets the completed export using the request recorder; do not activate Finder.
- `bf18-progress-after-close`: start a sufficiently long synthetic export, close only the export dialog, and assert the same editor's background job progresses and publishes a complete output.
- `bf18-warning-override`: use a contiguous source-time jump and a separate 80 ms silent picture flash. Require the BF14 warning to identify the flash, jump to it from the dialog, and retain the finding after the override publishes the movie.
- `bf18-video-range-pointer` and `bf18-video-range-keyboard`: set 603–604.5 s at 60 fps by dragging the strip or entering exact times. Reopen the editor and export without entering the range again. Require 90 frames, red and blue boundary pictures, sample-aligned audio against the synthetic source, and matching CLI output. The project file must not change.
- `bf18-video-range-selection`: switch between Entire timeline and Timeline selection. With two clips selected, jump to a BF14 warning in a third clip and override. Require the unchanged selection to export exactly 210 frames at 60 fps.

Example invocation, with a unique empty output directory under system temp:

```sh
proof_dir="$(mktemp -d /tmp/bf18-proof-preset.XXXXXX)"
PLASTIC_GUI_INVISIBLE=1 python3 -B tools/gui-proof/run.py "$proof_dir" --only bf18-preset-roundtrip --keep-temp
```

Use a different fresh output directory per `--only` run. The actual output directory must be created by the caller or runner empty; never reuse one. The test harness should additionally be run with the repository's Python safety tests. GUI proof execution itself belongs to the root orchestrator after the build.

The runner uses the editor's published control targets to drive the private socket. It captures the edited window or result and keeps observed values in `report.json`.

## Existing export proof IDs to preserve

Run each listed ID with the same fresh-output-directory command pattern, substituting its ID. The registered isolated cases include:

- `export-local-settings`, `export-path-finished`, `file-export-displayed-frame`, `export-preset-480p`, `export-preset-4k`, `export-quality-bitrate`, `export-encoding`, `export-keep-encoding`, `export-status-warning-log`, `export-failure-in-popover`, `export-cancel-preserves-destination`, and `export-cancel`.
- `export-missing-media-relink`, `viewer-toolbar-export-frame`, `export-project-tab-progress`, `export-missing-media-folder`, `export-container-h264`, `export-container-hevc`, `export-container-prores`, `export-container-mkv`, and `export-container-vp9`.
- `bf18-gif-trim-strip` (the separately owned GIF trim case).
- `r16-compact-export-accessibility`.
- `r5-export-status`, `r5-export-relink`, `r5-export-relink-folder`, `r5-export-frame`, `r5-export-diary`, and `r5-export-diary-failure`.
- BF18 timeline workflow checks for Final Cut / DaVinci and Premiere are registered as `bf18-timeline-finalcut` and `bf18-timeline-premiere`.

Isolated copies of the three legacy replace/cancel behaviors are registered under the same IDs: `export-replace-needs-confirm`, `export-replace-dismisses-without-write`, and `export-cancel-keeps-earlier-file`. The full-run legacy workflow also covers them; do not count them twice in one report.

The executable form for any registered isolated case is:

```sh
proof_dir="$(mktemp -d /tmp/bf18-existing-export.XXXXXX)"
PLASTIC_GUI_INVISIBLE=1 python3 -B tools/gui-proof/run.py "$proof_dir" --only export-path-finished --keep-temp
```

Require 60 GiB free before any BF18 proof run, regardless of the runner's generic default.

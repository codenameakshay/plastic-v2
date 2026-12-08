# macOS editor proof

Build the release versions of `plastic-cli` and `plastic-preview` before you run the proof.
The proof needs `ffmpeg`, `swiftc`, Screen Recording permission, and 40 GiB of free space.
It does not need Accessibility permission.

```sh
export PLASTIC_BENCH_PROJECT=/path/to/mah4-copy.plastic
python3 -B tools/gui-proof/run.py
python3 -B tools/gui-proof/run.py --only fit-overview
python3 -B tools/gui-proof/run.py --only chat-model-selection
python3 -B tools/gui-proof/run.py --only chat-skills-toggle
python3 -B tools/gui-proof/run.py --only preset-duotone
python3 -B tools/gui-proof/run.py --only app-context-and-seek
python3 -B tools/gui-proof/run.py --only app-play-and-pause
PLASTIC_GUI_INVISIBLE=1 python3 -B tools/gui-proof/run.py --only bf13-seek-scrub
PLASTIC_GUI_INVISIBLE=1 python3 -B tools/gui-proof/run.py --only bf21-stale-editor --keep-temp
PLASTIC_GUI_INVISIBLE=1 python3 -B tools/gui-proof/run.py --only bf22-stabilize-edit
# also bf22-stabilize-analyse, -multi, -compare, -badge, -hot-reload and -stale-restamp
PLASTIC_GUI_INVISIBLE=1 python3 -B tools/gui-proof/run.py --only fx-key-edit --keep-temp
# also fx-mask-edit and fx-audio-edit
PLASTIC_GUI_INVISIBLE=1 python3 -B tools/gui-proof/run.py --only long-edit-playback-and-seek --keep-temp
PLASTIC_GUI_INVISIBLE=1 python3 -B tools/gui-proof/run.py --only r17-long-edit-playback --keep-temp
PLASTIC_GUI_INVISIBLE=1 python3 -B tools/gui-proof/run.py --only r17-analysis-recovery --keep-temp
PLASTIC_GUI_INVISIBLE=1 python3 -B tools/gui-proof/run.py --only r17-transcript-editing --keep-temp
PLASTIC_GUI_INVISIBLE=1 python3 -B tools/gui-proof/run.py --only r18-resizable-panels --keep-temp
PLASTIC_GUI_INVISIBLE=1 python3 -B tools/gui-proof/run.py --only r18-transcript-search --keep-temp
PLASTIC_GUI_INVISIBLE=1 python3 -B tools/gui-proof/run.py --only r18-whisper-setup --keep-temp
python3 -B tools/gui-proof/run.py --only reopen
python3 -B tools/gui-proof/run.py --ui
python3 -B tools/gui-proof/run.py --bench
```

`--only STEP` runs the setup for that step, then exits with the step's result.
It keeps the target screenshot and report without recording a session video.
Use the ID after `gui:` or `gui-proof:` in the parity ledger.
`--ui` runs only the isolated editor checks. Each check starts with a fresh project.
With no mode or step, the proof also runs these checks after the main editor workflows.
The shader catalog checks need the installed reference editor CLI and read only its preset docs.
By default, the proof writes `report.json` and captures in a new system temp directory.
After a pass, it deletes that directory. After a failure, it prints and keeps the directory.
Use `--keep-temp` to keep the directory after a pass.
If you supply an output directory, the proof keeps it. It must be empty and under system temp or `.local/proofs/ui-8/`.
The real-project proof, long-edit playback check, and benchmark each make their own working copy of `PLASTIC_BENCH_PROJECT`.
They do not edit the supplied project.
The long-edit check records window captures across the cuts at 10:00 and after three exact seeks.
It compares the viewer with fresh renders with and without captions. Keep the output to inspect the captures and frame numbers.

The round-17 and round-18 checks require an invisible window, at least 60 GiB of free space, and a release editor built with
`PLASTIC_BUILD_R4_PROOF=1`. The runner assigns each check a disposable HOME and library.
The playback check plays 600–610 seconds of the 5,111-item edit in an APFS clone. It runs once with empty caches,
then again with the same renderer. The first cold picture must appear within two seconds of launch. The maximum
hold is 125 ms cold and 250 ms warm. Both passes require continuous audio and compare the three cuts with fresh renders.
The report separates the first picture, startup buffering, and in-play holds. It also distinguishes PCM relay starvation,
missing device callback blocks, and picture-gate holds from device-wide CoreAudio overload notices.
The analysis and transcript checks use disposable media. The search check jumps to three exact matches in 360 rows
and verifies live caption editing, saved pixels, unchanged timings, and undo.
The panel check drags each divider, resizes by keyboard, reopens the editor, and checks drawer actions at 840 × 560.
The Whisper check uses an offline model fixture to verify progress, cancellation, retry, and caption preservation.

The BF21 check also needs a second proof editor, selected by the absolute path in
`PLASTIC_BF21_NEXT_EDITOR`. Build and preserve the first CLI/editor pair with
`PLASTIC_BUILD_R4_PROOF=1` and point `PLASTIC_PROOF_BIN_DIR` at that pair. For the
second build only, add `bf21_future_optical_tilt: Option<f32>` to `Look`, with
`#[serde(default, skip_serializing_if = "Option::is_none")]`, and initialize it to
`None` in `Look::default` and the reference editor `Look` literal. Save the second binary
separately and revert the temporary model changes before running the proof. Allow
at least 60 GiB of free space for both builds and the run. This fixture-only field
must not ship. The check captures the actual restart banner, compares durable
project bytes after blocked actions and close, and then opens the same revision
with the second editor.

The proof launches the editor with `--no-activate`. Interactive cases send input only through a private, inherited socket.
The runner rejects `PLASTIC_GUI_PID_INPUT` before setup. Posting native events to an editor PID can activate it.
Named app control and Trash cases run without synthetic input. Set `PLASTIC_GUI_CAPTURE_ONLY=1` to reject interactive cases before launch.
Each Trash case creates a project and trashes only its copy in a private proof directory.
The recovery case restores that same copy and compares every file and directory against the untouched original.
The chat model step selects Opus and high effort, then checks the arguments that the fake CLI receives on start and resume.
The skills step checks that the fake CLI receives the guide for each enabled skill and no guide when all skills are off.
It captures the editor's window by ID, even if another window covers it.
If `screencapture` fails while the editor is running, the proof retries with ScreenCaptureKit on macOS 14 or later.
The proof fails if Plastic takes focus. Foreground changes between other apps are logged.
Set `PLASTIC_GUI_MIN_IDLE_SECONDS=600` to require ten minutes of HID idle time before proof setup and before every editor launch.
If HID input occurs during a step, the proof logs `user active; cursor check skipped`.
Otherwise it requires the system cursor to stay in place. No step sends real HID input.

Each editor runs in its own process group. The runner stops and reaps the group on exit.
The editor watches a private stdin pipe only with `--no-activate`, a valid proof input socket, and `PLASTIC_PROOF_STDIN_LEASE=1`.
If the runner is killed, EOF makes the editor stop its group.
The activation watcher uses its own pipe so it also exits if the runner is killed.
The app cases use the CLI and MCP server for commands. They wait for the displayed frame after acknowledgement.
The reopen case saves and closes its fixture, then uses `plastic project open` without `--focus`.
A separate lease owns that launch group before the CLI reports the new preview PID.

`python3 -B -m unittest discover -s tools/gui-proof -v` runs the safety and real-editor lifecycle tests.
`python3 -B -m unittest discover -s tools/gui-proof -p 'gui_reproof*.py' -v` checks launch guards and disposable
Trash fixtures. It does not use macOS Trash or open an editor.
With a release GUI build and a macOS desktop session, run `parity::tests::gui_verifier_timeout_reaps_real_editor`
with Cargo's `--ignored` test option to check the parity timeout against the real editor.

`--bench` measures 10 seconds of playback at 00:18 and 10:00.
It checks that the CPU is at least 90% idle before each run and writes `bench.json`.
Run it when other workers are not building or rendering on the machine.

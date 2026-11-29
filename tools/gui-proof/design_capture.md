# Editor design captures

Use these captures to compare the editor across design rounds. Each run uses
synthetic media and a separate project library. The capture command does not
post input or activate the editor.

Build `plastic` and `plastic-preview` in release mode with
`PLASTIC_BUILD_R4_PROOF=1`. Use a Retina display and grant Screen Recording
permission before the run. The capture command does not request permission.

```sh
python3 -B tools/gui-proof/design_capture.py ~/Movies/plastic-review/design-9/round-0/b/
```

If the binaries are outside `target/release`, pass `--bin-dir` or set
`PLASTIC_PROOF_BIN_DIR`. Use `--mini` to capture two surfaces. Choose an empty
output directory inside `~/Movies/plastic-review/design-9/`.

The command waits for the quiet window before launch. It checks the frontmost
app and the proof window level before and after each capture. It stops if these
checks fail. Read `index.md` for the image list and `capture.json` for the check
results. A run that stops after launch leaves a partial index with
`"complete": false` in the receipt.

The command captures the 2x image by window ID and reduces it to 1x. Chat,
export progress, and media insights use fixed fixtures. The recipe detail
uses a local preview from the bundled catalog.

To test the index and file set with a real invisible window, run:

```sh
PLASTIC_DESIGN_TEST_GUI=1 python3 -B tools/gui-proof/design_capture_test.py
```

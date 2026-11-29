# Camera and screen fixture

This bundle starts with full camera. At 2 s it cuts to side-by-side, and at 4 s it cuts to bottom-right picture-in-picture. At 4.6 s the first zoom ramp is halfway through its 0.8 s ease-in. The `camera` media entry deliberately has a bundle-owned `nativePath` and no `filePath`.

The core test reads `project.json`. It checks the imported layout and the four sets of rectangles that the reference editor produced. `timeline.tsx` describes the same sequence in source form. The GUI proof can use synthetic clips or a supplied copy with real footage.

To repeat the real-footage proof, copy `project.json` and `timeline.tsx` to a scratch `sequence.bundle` bundle. Put the round 11 camera fixture in `media/camera.mp4`. Generate a screen test pattern at 640×360 and 30 fps as `media/screen.mp4`. Both sources need at least six seconds.

`reference.mjs` calls the installed reference editor Node compositor. Copy the packaged CLI `chunks` directory to scratch. Make the Node packages `@napi-rs/canvas`, `sharp`, `puppeteer-core`, and `zod` available to those chunks from the scratch directory. Pass the copied chunk directory, the scratch bundle, the reference output directory, an ffmpeg wrapper that adds `-nostdin`, and the path to `ffprobe`. The adapter writes PNGs and `rectangles.json` without opening the reference editor. It depends on that release's chunk names.

The comparison runner expects `sequence.bundle` and `reference/` under the same proof directory. Run `node tools/gui-proof/layout-evidence.mjs <proof-directory>` from the checkout after the release build. Pass the `layout-preview` directory from a `tools/gui-proof/run.py` run as a second argument to include the captured editor. Set `PLASTIC_LAYOUT_PROOF_BUNDLE` to the scratch bundle when you run the GUI proof. The output includes the six-second movie, the comparison sheet, the image similarity scores, and the CLI and MCP edit results.
